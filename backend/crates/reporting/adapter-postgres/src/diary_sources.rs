// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_platform_db::with_org_snapshot;
use futures::TryStreamExt;

impl PgKpiRepository {
    /// Generate the dated diary from one tenant snapshot. Build text as records
    /// arrive so the complete diary does not also materialize a copy of each row.
    pub(super) async fn generate_work_diary_body(
        &self,
        query: &WorkDiaryQuery,
    ) -> Result<WorkDiaryBody, PgReportingError> {
        let notes = self.export_source_notes().await?;
        let org = current_org().map_err(KernelError::from)?;
        let date = query.date;
        let next = date
            .next_day()
            .ok_or_else(|| KernelError::validation("work diary date overflow"))?;
        let scope = query.audience.clone();
        with_org_snapshot(&self.pool, org, move |tx| {
            Box::pin(async move {
                let previous_results = diary_text(tx, results(date, &scope), false).await?;
                let today_plans = diary_text(tx, plans(next, &scope), true).await?;
                let mut urgent_actions = Vec::new();
                let mut sql = actions(date, &scope);
                let mut rows = sql.build().fetch(tx.as_mut());
                while let Some(row) = rows.try_next().await? {
                    urgent_actions.push(action_entry_from_row(&row)?);
                }
                Ok(WorkDiaryBody {
                    previous_results,
                    today_plans,
                    urgent_actions,
                    source_notes: notes,
                })
            })
        })
        .await
    }
}
async fn diary_text(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    mut query: QueryBuilder<Postgres>,
    plans: bool,
) -> Result<String, PgReportingError> {
    let mut rows = query.build().fetch(tx.as_mut());
    let mut text = String::new();
    while let Some(row) = rows.try_next().await? {
        let row = daily_status_row_from_row(&row)?;
        let note = if plans {
            row.result_note
                .as_deref()
                .filter(|note| !note.trim().is_empty())
                .unwrap_or(&row.symptom)
        } else {
            &row.symptom
        };
        if !text.is_empty() {
            text.push('\n');
        }
        text.push_str(&format!(
            "▶ {} {} {}",
            row.site_name,
            management_no_display(row.management_no).unwrap_or_default(),
            note
        ));
    }
    if text.is_empty() {
        text.push_str(if plans {
            "예정 업무 없음"
        } else {
            "완료 업무 없음"
        });
    }
    Ok(text)
}

pub(super) fn results(
    date: Date,
    audience: &console_kernel_core::BranchAudience,
) -> QueryBuilder<Postgres> {
    let (start, end) = day_bounds(date);
    let mut builder = QueryBuilder::<Postgres>::new(
        r#"
            SELECT
                w.created_at::date AS request_date,
                s.name AS site_name,
                e.management_no,
                e.model,
                e.vin,
                w.symptom,
                primary_assignment.mechanic_name,
                w.target_due_at::date AS scheduled_date,
                completion_approval.approved_at::date AS completed_date,
                w.action_taken AS result_note,
                w.priority,
                w.status
            FROM work_orders w
            JOIN registry_equipment e ON e.id = w.equipment_id
            JOIN registry_sites s ON s.id = w.site_id
            JOIN LATERAL (
                SELECT approved_at
                FROM work_order_approval_steps
                WHERE work_order_id = w.id
                  AND role IN ('EXECUTIVE', 'ADMIN')
                  AND status = 'APPROVED'
                  AND approved_at IS NOT NULL
                ORDER BY CASE role WHEN 'EXECUTIVE' THEN 1 ELSE 2 END, step_order DESC
                LIMIT 1
            ) completion_approval ON TRUE
            LEFT JOIN LATERAL (
                SELECT u.display_name AS mechanic_name
                FROM work_order_assignments a
                JOIN person_accounts_current u ON u.id = a.mechanic_id
                WHERE a.work_order_id = w.id
                  AND a.role = 'PRIMARY'
                ORDER BY a.assigned_at, a.id
                LIMIT 1
            ) primary_assignment ON TRUE
            WHERE w.status = 'FINAL_COMPLETED'
              AND completion_approval.approved_at >=
            "#,
    );
    builder.push_bind(start);
    builder.push(" AND completion_approval.approved_at < ");
    builder.push_bind(end);
    builder.push(" AND ");
    push_audience_filter(&mut builder, audience, "w.branch_id");
    builder.push(" ORDER BY completion_approval.approved_at, w.request_no");
    builder
}

pub(super) fn plans(
    date: Date,
    audience: &console_kernel_core::BranchAudience,
) -> QueryBuilder<Postgres> {
    let mut builder = QueryBuilder::<Postgres>::new(
        r#"
            SELECT
                w.created_at::date AS request_date,
                COALESCE(s.name, i.description) AS site_name,
                e.management_no,
                e.model,
                e.vin,
                COALESCE(w.symptom, i.description) AS symptom,
                u.display_name AS mechanic_name,
                COALESCE(w.target_due_at::date, p.plan_date) AS scheduled_date,
                NULL::date AS completed_date,
                i.description AS result_note,
                COALESCE(w.priority, 'UNSET') AS priority,
                COALESCE(w.status, p.status) AS status
            FROM daily_work_plans p
            JOIN daily_work_plan_items i ON i.plan_id = p.id
            JOIN person_accounts_current u ON u.id = p.mechanic_id
            LEFT JOIN work_orders w ON w.id = i.work_order_id
            LEFT JOIN registry_equipment e ON e.id = w.equipment_id
            LEFT JOIN registry_sites s ON s.id = w.site_id
            WHERE p.plan_date =
            "#,
    );
    builder.push_bind(date);
    builder.push(" AND p.status IN ('APPROVED', 'FINAL_CONFIRMED') AND ");
    push_audience_filter(&mut builder, audience, "p.branch_id");
    builder.push(" ORDER BY u.display_name, i.sort_order, i.id");
    builder
}

pub(super) fn actions(
    date: Date,
    audience: &console_kernel_core::BranchAudience,
) -> QueryBuilder<Postgres> {
    let (start, end) = day_bounds(date);
    let mut builder = QueryBuilder::<Postgres>::new(
        r#"
            SELECT
                s.name AS site_name,
                e.management_no,
                w.diagnosis,
                w.action_taken
            FROM work_orders w
            JOIN registry_equipment e ON e.id = w.equipment_id
            JOIN registry_sites s ON s.id = w.site_id
            JOIN LATERAL (
                SELECT approved_at
                FROM work_order_approval_steps
                WHERE work_order_id = w.id
                  AND role IN ('EXECUTIVE', 'ADMIN')
                  AND status = 'APPROVED'
                  AND approved_at IS NOT NULL
                ORDER BY CASE role WHEN 'EXECUTIVE' THEN 1 ELSE 2 END, step_order DESC
                LIMIT 1
            ) completion_approval ON TRUE
            WHERE completion_approval.approved_at >=
            "#,
    );
    builder.push_bind(start);
    builder.push(" AND completion_approval.approved_at < ");
    builder.push_bind(end);
    builder.push(" AND (w.diagnosis IS NOT NULL OR w.action_taken IS NOT NULL) AND ");
    push_audience_filter(&mut builder, audience, "w.branch_id");
    builder.push(" ORDER BY completion_approval.approved_at, w.request_no");
    builder
}

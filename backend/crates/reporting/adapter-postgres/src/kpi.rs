// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_platform_db::with_org_snapshot;
use console_reporting_domain::KpiAccumulator;
use futures::TryStreamExt;

impl PgKpiRepository {
    /// Build the authorized report without retaining an index of individual work orders.
    pub async fn query_summary(&self, query: KpiQuery) -> Result<KpiReport, KpiQueryError> {
        self.query_kpis_inner(query, KpiAccumulator::default())
            .await
    }
    pub(super) async fn query_kpis_inner(
        &self,
        query: KpiQuery,
        mut accumulator: KpiAccumulator,
    ) -> Result<KpiReport, KpiQueryError> {
        if query.period.start >= query.period.end {
            return Err(KernelError::validation("KPI period start must be before end").into());
        }
        let unavailable = self.unavailable_source_metrics().await?;
        let inspections = unavailable
            .iter()
            .all(|m| m.metric != KpiMetric::InspectionPlanCompletionRate);
        let dispatches = unavailable
            .iter()
            .all(|m| m.metric != KpiMetric::P1AcceptanceRate);
        let org = current_org().map_err(KernelError::from)?;
        let mut report = with_org_snapshot::<_, _, PgReportingError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                {
                    let mut sql = work_order_source(&query);
                    let mut rows = sql.build().fetch(tx.as_mut());
                    while let Some(row) = rows.try_next().await? {
                        accumulator.add_work_order(&record_from_row(&row)?);
                    }
                }
                if inspections {
                    let mut sql = inspection_source(&query);
                    let mut rows = sql.build().fetch(tx.as_mut());
                    while let Some(row) = rows.try_next().await? {
                        accumulator.add_inspection(&inspection_record_from_row(&row)?);
                    }
                }
                if dispatches {
                    let mut sql = p1_source(&query);
                    let mut rows = sql.build().fetch(tx.as_mut());
                    while let Some(row) = rows.try_next().await? {
                        accumulator.add_dispatch(&p1_record_from_row(&row)?);
                    }
                }
                Ok(accumulator.finish(query.period, query.scope, unavailable))
            })
        })
        .await
        .map_err(|e| KpiQueryError::Database(e.to_string()))?;
        self.resolve_scope_names(&mut report).await?;
        Ok(report)
    }
}
fn work_order_source(query: &KpiQuery) -> QueryBuilder<Postgres> {
    let mut builder = QueryBuilder::<Postgres>::new(
        r#"
            SELECT
                w.id AS work_order_id,
                w.branch_id,
                b.region_id,
                primary_assignment.mechanic_id AS technician_id,
                w.status,
                w.priority,
                w.result_type,
                w.delay_reason,
                w.created_at,
                first_start.occurred_at AS first_in_progress_at,
                completion_approval.approved_at,
                w.target_due_at
            FROM work_orders w
            JOIN branches b ON b.id = w.branch_id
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
                SELECT occurred_at
                FROM work_order_status_history
                WHERE work_order_id = w.id
                  AND to_status = 'IN_PROGRESS'
                ORDER BY occurred_at, id
                LIMIT 1
            ) first_start ON TRUE
            LEFT JOIN LATERAL (
                SELECT mechanic_id
                FROM work_order_assignments
                WHERE work_order_id = w.id
                  AND role = 'PRIMARY'
                ORDER BY assigned_at, id
                LIMIT 1
            ) primary_assignment ON TRUE
            WHERE completion_approval.approved_at >=
            "#,
    );
    builder.push_bind(query.period.start);
    builder.push(" AND completion_approval.approved_at < ");
    builder.push_bind(query.period.end);
    builder.push(" AND w.kpi_excluded = FALSE");
    builder.push(
        r#"
            AND NOT EXISTS (
                SELECT 1
                FROM kpi_exclusions ex
                WHERE ex.scope = 'WORK_ORDER'
                  AND ex.target_id = w.id
                  AND ex.revoked_at IS NULL
            )
            AND NOT EXISTS (
                SELECT 1
                FROM outsource_works ow
                JOIN kpi_exclusions ex
                  ON ex.scope = 'OUTSOURCE'
                 AND ex.target_id = ow.id
                 AND ex.revoked_at IS NULL
                WHERE ow.work_order_id = w.id
            )
            AND
            "#,
    );
    push_branch_scope_filter(&mut builder, &query.branch_scope);
    push_requested_scope_filter(&mut builder, query.scope);
    builder
}

fn inspection_source(query: &KpiQuery) -> QueryBuilder<Postgres> {
    let mut builder = QueryBuilder::<Postgres>::new(
        r#"
            SELECT
                s.id AS schedule_id,
                s.branch_id,
                b.region_id,
                s.mechanic_id AS technician_id,
                s.completed_at IS NOT NULL AND s.completed_at <
            "#,
    );
    builder.push_bind(query.period.end);
    builder.push(
        r#" AS completed
            FROM regular_inspection_schedules s
            JOIN branches b ON b.id = s.branch_id
            WHERE s.status <> 'CANCELLED'
              AND s.due_date >=
            "#,
    );
    builder.push_bind(query.period.start.date());
    builder.push(" AND s.due_date < ");
    builder.push_bind(query.period.end.date());
    builder.push(" AND ");
    push_branch_column_filter(&mut builder, &query.branch_scope, "s.branch_id");
    push_requested_inspection_scope_filter(&mut builder, query.scope);
    builder
}

fn p1_source(query: &KpiQuery) -> QueryBuilder<Postgres> {
    let mut builder = QueryBuilder::<Postgres>::new(
        r#"
            SELECT
                d.id AS dispatch_id,
                d.branch_id,
                b.region_id,
                COALESCE(d.auto_assigned_mechanic_id, accept.user_id) AS technician_id,
                (d.status = 'AUTO_ASSIGNED' OR accept.user_id IS NOT NULL) AS accepted
            FROM p1_dispatches d
            JOIN branches b ON b.id = d.branch_id
            LEFT JOIN LATERAL (
                SELECT user_id
                FROM p1_dispatch_responses
                WHERE dispatch_id = d.id
                  AND response = 'ACCEPT'
                ORDER BY responded_at, id
                LIMIT 1
            ) accept ON TRUE
            WHERE d.accept_window_started_at >=
            "#,
    );
    builder.push_bind(query.period.start);
    builder.push(" AND d.accept_window_started_at < ");
    builder.push_bind(query.period.end);
    builder.push(" AND ");
    push_branch_column_filter(&mut builder, &query.branch_scope, "d.branch_id");
    push_requested_p1_scope_filter(&mut builder, query.scope);
    builder
}

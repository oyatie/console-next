// SPDX-License-Identifier: LicenseRef-Proprietary
//! Filtered listing query for payroll draft runs (`GET /api/v1/payroll/runs`).

use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::{DEFAULT_LIMIT, MAX_LIMIT, PayrollRunPage, PgPayrollError, run_summary_from_row};

/// Optional filter predicates for `GET /api/v1/payroll/runs`.
#[derive(Debug, Clone, Default)]
pub struct RunListFilter {
    pub permitted_workplaces: Option<Vec<Uuid>>,
    pub pay_group_id: Option<Uuid>,
    pub legal_entity_id: Option<Uuid>,
    pub workplace_id: Option<Uuid>,
    pub attribution_month: Option<String>,
    pub sensitive_only: bool,
}

/// Org-scoped page of payroll draft runs, newest period first. Runs of pay
/// groups are left out: this caller has no visible set to admit them.
pub async fn list_runs_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<PayrollRunPage, PgPayrollError> {
    list_runs_with_filter_in_tx(tx, limit, offset, &RunListFilter::default(), &[]).await
}

/// Filtered org-scoped page of payroll draft runs, newest period first. A run of
/// a pay group outside `visible` is left out of the page and of its total.
pub async fn list_runs_filtered_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    limit: Option<i64>,
    offset: Option<i64>,
    pay_group_id: Option<Uuid>,
    legal_entity_id: Option<Uuid>,
    visible: &[Uuid],
) -> Result<PayrollRunPage, PgPayrollError> {
    let filter = RunListFilter {
        pay_group_id,
        legal_entity_id,
        ..Default::default()
    };
    list_runs_with_filter_in_tx(tx, limit, offset, &filter, visible).await
}

/// Filtered org-scoped page of payroll draft runs, newest period first. A run of
/// a pay group outside `visible` is left out of the page and of its total.
pub async fn list_runs_with_filter_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    limit: Option<i64>,
    offset: Option<i64>,
    filter: &RunListFilter,
    visible: &[Uuid],
) -> Result<PayrollRunPage, PgPayrollError> {
    let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = offset.unwrap_or(0).max(0);
    let total: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) \
         FROM payroll_draft_runs r \
         LEFT JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id \
         WHERE ($1::uuid IS NULL OR r.pay_group_id = $1) \
           AND ($2::uuid IS NULL OR g.legal_entity_id = $2) \
           AND ($3::uuid IS NULL OR EXISTS ( \
                 SELECT 1 FROM payroll_draft_lines l \
                 WHERE l.org_id = r.org_id AND l.run_id = r.id AND l.workplace_id = $3 \
               )) \
           AND ($4::text IS NULL OR COALESCE(to_char(r.attribution_month, 'YYYY-MM'), to_char(r.period_start, 'YYYY-MM')) = $4) \
           AND (NOT $5::bool OR (r.pay_group_id IS NOT NULL AND COALESCE(g.sensitive, true))) \
           AND (r.pay_group_id IS NULL OR r.pay_group_id = ANY($6))
          AND ($7::uuid[] IS NULL OR EXISTS (
              SELECT 1 FROM payroll_line_placements p
              WHERE p.org_id = r.org_id AND p.run_id = r.id
                AND (r.pay_group_id IS NULL OR p.legal_entity_id = g.legal_entity_id)
                AND ($3::uuid IS NULL OR p.workplace_id = $3)
                AND p.workplace_id = ANY($7) AND p.current_workplace_id = ANY($7)
          ))",
    )
    .bind(filter.pay_group_id)
    .bind(filter.legal_entity_id)
    .bind(filter.workplace_id)
    .bind(filter.attribution_month.as_deref())
    .bind(filter.sensitive_only)
    .bind(visible)
    .bind(filter.permitted_workplaces.as_deref())
    .fetch_one(tx.as_mut())
    .await?;

    let rows = sqlx::query(
        r#"
        SELECT r.id, g.legal_entity_id, r.pay_group_id, r.kind,
               to_char(r.attribution_month, 'YYYY-MM') AS attribution_month,
               r.pay_date, r.period_start, r.period_end,
               r.variable_period_start, r.variable_period_end, r.attendance_cutoff_date,
               r.source_label, r.status, r.calculation_enabled, r.created_by,
               r.approved_by, r.approved_at, r.close_receipt, r.submitted_by,
               r.submitted_at, r.decided_by, r.decided_at, r.decision_reason,
               r.approval_ref, r.created_at, r.updated_at
        FROM payroll_draft_runs r
        LEFT JOIN pay_groups g ON g.org_id = r.org_id AND g.id = r.pay_group_id
        WHERE ($1::uuid IS NULL OR r.pay_group_id = $1)
          AND ($2::uuid IS NULL OR g.legal_entity_id = $2)
          AND ($3::uuid IS NULL OR EXISTS (
                SELECT 1 FROM payroll_draft_lines l
                WHERE l.org_id = r.org_id AND l.run_id = r.id AND l.workplace_id = $3
              ))
          AND ($4::text IS NULL OR COALESCE(to_char(r.attribution_month, 'YYYY-MM'), to_char(r.period_start, 'YYYY-MM')) = $4)
          AND (NOT $5::bool OR (r.pay_group_id IS NOT NULL AND COALESCE(g.sensitive, true)))
          AND (r.pay_group_id IS NULL OR r.pay_group_id = ANY($8))
          AND ($9::uuid[] IS NULL OR EXISTS (
              SELECT 1 FROM payroll_line_placements p
              WHERE p.org_id = r.org_id AND p.run_id = r.id
                AND (r.pay_group_id IS NULL OR p.legal_entity_id = g.legal_entity_id)
                AND ($3::uuid IS NULL OR p.workplace_id = $3)
                AND p.workplace_id = ANY($9) AND p.current_workplace_id = ANY($9)
          ))
        ORDER BY r.period_start DESC, r.period_end DESC, r.id DESC
        LIMIT $6 OFFSET $7
        "#,
    )
    .bind(filter.pay_group_id)
    .bind(filter.legal_entity_id)
    .bind(filter.workplace_id)
    .bind(filter.attribution_month.as_deref())
    .bind(filter.sensitive_only)
    .bind(limit)
    .bind(offset)
    .bind(visible)
    .bind(filter.permitted_workplaces.as_deref())
    .fetch_all(tx.as_mut())
    .await?;

    let mut items = rows
        .iter()
        .map(run_summary_from_row)
        .collect::<Result<Vec<_>, _>>()?;

    if filter.permitted_workplaces.is_some() {
        for run in &mut items {
            run.restrict_to_register();
        }
    }
    Ok(PayrollRunPage {
        items,
        total,
        limit,
        offset,
    })
}

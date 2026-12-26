// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run's payslip delivery: issued and acknowledged payslips, and the people not reached.

use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::recipients::{unlinked_payslip_recipients_in_tx, unpaid_payslip_recipients_in_tx};
use super::{
    DEFAULT_LIMIT, LifecycleError, MAX_LIMIT, PayslipDeliveryItem, PayslipDeliverySummary,
    invalid_state, run_head,
};

/// Record the delivered inbox docs and flip the run to ISSUED. Idempotent:
/// links insert `ON CONFLICT DO NOTHING`, and re-issuance on an already-ISSUED
/// run delivers any newly linked employees without duplicating prior deliveries.
pub async fn record_payslip_deliveries_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    deliveries: &[(Uuid, Uuid, Uuid)],
) -> Result<(), LifecycleError> {
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Err(LifecycleError::NotFound);
    };
    if run.status != "PAID" && run.status != "ISSUED" {
        return Err(invalid_state("record payslip deliveries for", &run.status));
    }
    if deliveries.is_empty() {
        return Err(LifecycleError::NoDeliverablePayslips);
    }
    sqlx::query(
        "INSERT INTO payroll_payslip_deliveries \
         (org_id, run_id, line_id, employee_id, inbox_doc_id) \
         SELECT r.org_id, r.id, d.* FROM payroll_draft_runs r \
         CROSS JOIN unnest($2::uuid[], $3::uuid[], $4::uuid[]) d WHERE r.id = $1 \
         ON CONFLICT (org_id, run_id, line_id) DO NOTHING",
    )
    .bind(run_id)
    .bind(deliveries.iter().map(|d| d.0).collect::<Vec<_>>())
    .bind(deliveries.iter().map(|d| d.1).collect::<Vec<_>>())
    .bind(deliveries.iter().map(|d| d.2).collect::<Vec<_>>())
    .execute(tx.as_mut())
    .await?;
    if run.status == "PAID" {
        sqlx::query(
            "UPDATE payroll_draft_runs SET status = 'ISSUED', updated_at = now() WHERE id = $1",
        )
        .bind(run_id)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(())
}

pub async fn payslip_delivery_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    limit: Option<i64>,
    offset: Option<i64>,
) -> Result<Option<PayslipDeliverySummary>, LifecycleError> {
    if run_head(tx, run_id, false).await?.is_none() {
        return Ok(None);
    }
    let limit = limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT);
    let offset = offset.unwrap_or(0).max(0);
    // The document is looked up for each payslip: joined, the inbox was read anew for each while the
    // statistics did not know the run's.
    let counts = sqlx::query(
        "SELECT COUNT(*)::BIGINT AS issued, \
                COUNT((SELECT i.confirmed_at FROM inbox_docs i WHERE i.id = d.inbox_doc_id))::BIGINT AS acknowledged \
         FROM payroll_payslip_deliveries d \
         WHERE d.run_id = $1",
    )
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    let issued: i64 = counts.try_get("issued")?;
    let acknowledged: i64 = counts.try_get("acknowledged")?;
    let rows = sqlx::query(
        "SELECT d.line_id, d.employee_id, d.inbox_doc_id, d.issued_at, \
                (SELECT i.confirmed_at FROM inbox_docs i WHERE i.id = d.inbox_doc_id) AS confirmed_at, \
                l.employee_display_name, e.employee_number \
         FROM payroll_payslip_deliveries d \
         JOIN payroll_draft_lines l ON l.org_id = d.org_id AND l.id = d.line_id \
         LEFT JOIN employees e ON e.org_id = l.org_id AND e.id = l.employee_id \
         WHERE d.run_id = $1 \
         ORDER BY d.issued_at, d.line_id \
         LIMIT $2 OFFSET $3",
    )
    .bind(run_id)
    .bind(limit)
    .bind(offset)
    .fetch_all(tx.as_mut())
    .await?;
    let items = rows
        .iter()
        .map(|row| {
            Ok(PayslipDeliveryItem {
                line_id: row.try_get("line_id")?,
                employee_id: row.try_get("employee_id")?,
                employee_display_name: row.try_get("employee_display_name")?,
                employee_number: row.try_get("employee_number")?,
                inbox_doc_id: row.try_get("inbox_doc_id")?,
                issued_at: row.try_get("issued_at")?,
                acknowledged_at: row.try_get("confirmed_at")?,
            })
        })
        .collect::<Result<Vec<_>, LifecycleError>>()?;
    let unlinked_employees = unlinked_payslip_recipients_in_tx(tx, run_id).await?;
    let unpaid_held = unpaid_payslip_recipients_in_tx(tx, run_id).await?;
    Ok(Some(PayslipDeliverySummary {
        run_id,
        issued,
        acknowledged,
        items,
        unlinked_employees,
        unpaid_held,
        total: issued,
        limit,
        offset,
    }))
}

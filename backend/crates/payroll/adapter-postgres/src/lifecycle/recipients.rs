// SPDX-License-Identifier: LicenseRef-Proprietary
//! Calculated lines a payslip issue does not reach: no linked user account, or pay the
//! bank transfer file left unpaid.

use serde::Serialize;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use super::LifecycleError;

/// A calculated payroll line whose employee currently has no linked user
/// account to receive an inbox payslip.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UnlinkedPayslipRecipient {
    pub line_id: Uuid,
    pub employee_id: Option<Uuid>,
    pub employee_display_name: String,
}

/// Lists calculated lines in `run_id` that have not yet been delivered and have
/// no linked user account.
pub(super) async fn unlinked_payslip_recipients_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Vec<UnlinkedPayslipRecipient>, LifecycleError> {
    let rows = sqlx::query(
        "SELECT DISTINCT ON (c.line_id) c.line_id, l.employee_id, l.employee_display_name \
         FROM payroll_current_line_calculations c \
         JOIN payroll_draft_lines l ON l.org_id = c.org_id AND l.id = c.line_id \
         LEFT JOIN users u ON u.org_id = l.org_id AND u.employee_id = l.employee_id \
         WHERE c.run_id = $1 \
           AND u.id IS NULL \
           AND NOT EXISTS ( \
               SELECT 1 FROM payroll_payslip_deliveries d \
               WHERE d.org_id = c.org_id AND d.run_id = c.run_id AND d.line_id = c.line_id \
           ) \
         ORDER BY c.line_id, c.version DESC",
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;
    rows.iter()
        .map(|row| {
            Ok(UnlinkedPayslipRecipient {
                line_id: row.try_get("line_id")?,
                employee_id: row.try_get("employee_id")?,
                employee_display_name: row.try_get("employee_display_name")?,
            })
        })
        .collect()
}

/// Calculated lines with approved net pay that the file submitted to the bank left out, on a
/// run whose bank file was downloaded. Their payslips are held: a payslip never states pay to
/// someone the bank file did not pay. A run whose file was never downloaded is paid outside
/// this system, so nothing here knows what reached the bank, and it holds none.
pub async fn unpaid_payslip_recipients_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Vec<UnlinkedPayslipRecipient>, LifecycleError> {
    let rows = sqlx::query(
        "SELECT c.line_id, l.employee_id, l.employee_display_name \
         FROM payroll_current_line_calculations c \
         JOIN payroll_draft_lines l ON l.org_id = c.org_id AND l.id = c.line_id \
         JOIN payroll_disbursements d ON d.org_id = c.org_id AND d.run_id = c.run_id \
         JOIN payroll_draft_runs r ON r.org_id = c.org_id AND r.id = c.run_id \
         WHERE c.run_id = $1 AND c.net_won > 0 AND d.submitted_transfer IS NOT NULL \
           AND r.bank_transfer_file IS NOT NULL \
           AND NOT EXISTS (SELECT 1 FROM jsonb_array_elements(d.submitted_transfer) f \
                           WHERE f->>'line_id' = c.line_id::text) \
         ORDER BY l.employee_display_name, c.line_id",
    )
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?;
    rows.iter()
        .map(|row| {
            Ok(UnlinkedPayslipRecipient {
                line_id: row.try_get("line_id")?,
                employee_id: row.try_get("employee_id")?,
                employee_display_name: row.try_get("employee_display_name")?,
            })
        })
        .collect()
}

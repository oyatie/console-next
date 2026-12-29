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
    let rows = sqlx::query(concat!(
        "SELECT c.line_id, l.employee_id, l.employee_display_name \
         FROM payroll_draft_lines l JOIN ",
        calculation_in_force!("$1"),
        " LEFT JOIN users u ON u.org_id = l.org_id AND u.employee_id = l.employee_id \
         WHERE l.run_id = $1 \
           AND u.id IS NULL \
           AND l.id NOT IN (SELECT d.line_id FROM payroll_payslip_deliveries d WHERE d.run_id = $1) \
         ORDER BY c.line_id",
    ))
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
    let rows = sqlx::query(concat!(
        "SELECT c.line_id, l.employee_id, l.employee_display_name \
         FROM payroll_draft_lines l JOIN ",
        calculation_in_force!("$1"),
        " JOIN payroll_disbursements d ON d.org_id = l.org_id AND d.run_id = l.run_id \
         JOIN payroll_draft_runs r ON r.org_id = l.org_id AND r.id = l.run_id \
         WHERE l.run_id = $1 AND c.net_won > 0 AND d.submitted_transfer IS NOT NULL \
           AND r.bank_transfer_file IS NOT NULL \
           AND c.line_id::text NOT IN ( \
               SELECT f->>'line_id' FROM payroll_disbursements s \
               CROSS JOIN LATERAL jsonb_array_elements(s.submitted_transfer) f \
               WHERE s.run_id = $1 AND f->>'line_id' IS NOT NULL) \
         ORDER BY l.employee_display_name, c.line_id",
    ))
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

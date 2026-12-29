// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who sent the run back, when and why, for whoever has to work on it.
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Clone, serde::Serialize, sqlx::FromRow)]
pub struct RunRejection {
    /// `REJECTED` or `RETURNED`.
    pub decision: String,
    pub decided_by_name: Option<String>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub decided_at: Option<OffsetDateTime>,
    pub reason_code: Option<String>,
    pub comment: Option<String>,
}

/// The latest round's rejection. Withdrawing the run keeps it; submitting it again opens a new
/// round, which has none. A reader of part of the run is told nothing: it may name the others.
pub(crate) async fn rejection_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    scoped: bool,
) -> Result<Option<RunRejection>, sqlx::Error> {
    if scoped {
        return Ok(None);
    }
    sqlx::query_as(
        "SELECT s.decision, a.display_name AS decided_by_name, s.decided_at, s.reason_code, s.comment \
         FROM payroll_run_approval_steps s \
         LEFT JOIN person_accounts_current a ON a.org_id = s.org_id AND a.id = s.decided_by \
         WHERE s.run_id = $1 AND s.decision IN ('REJECTED', 'RETURNED') \
           AND s.round = (SELECT max(m.round) FROM payroll_run_approval_steps m WHERE m.run_id = $1) \
         ORDER BY s.step_order DESC LIMIT 1",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await
}

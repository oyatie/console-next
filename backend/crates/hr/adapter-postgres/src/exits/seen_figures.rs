// SPDX-License-Identifier: LicenseRef-Proprietary
//! Settlement figures are replaced, confirmed and filed by someone who has seen the ones on
//! record: a correction somebody else saved meanwhile is never overwritten or filed unread.

use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::HrError;
use crate::corrections::refusal;

/// Refuses a write made from the settlement computed at `seen` when another one is on record.
/// The caller holds the lock of the case.
///
/// # Errors
/// 409 `settlement_changed`, or a database fault.
pub(super) async fn refuse_unseen_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    case_id: Uuid,
    seen: Option<OffsetDateTime>,
) -> Result<(), HrError> {
    let on_record: Option<OffsetDateTime> = sqlx::query_scalar(
        "SELECT generated_at FROM employee_exit_settlement_packages WHERE org_id = $1 AND exit_case_id = $2",
    )
    .bind(org)
    .bind(case_id)
    .fetch_optional(tx.as_mut())
    .await?;
    if seen.is_none() || on_record == seen {
        return Ok(());
    }
    Err(refusal(
        http::StatusCode::CONFLICT,
        "settlement_changed",
        "the settlement was computed again since it was read; read it again first",
    ))
}

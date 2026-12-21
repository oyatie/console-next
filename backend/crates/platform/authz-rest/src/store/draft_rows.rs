// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{DraftRecord, PgCedarError};
use console_kernel_core::KernelError;
use sqlx::{PgConnection, Row};
use time::OffsetDateTime;
use uuid::Uuid;

pub(super) fn require_version(
    current: &DraftRecord,
    expected: OffsetDateTime,
) -> Result<(), PgCedarError> {
    if current.updated_at != expected {
        return Err(
            KernelError::conflict("the policy draft changed, reload it before continuing").into(),
        );
    }
    Ok(())
}

macro_rules! draft_select {
    ($tail:literal) => {
        concat!(
            r#"SELECT id, draft_key, title, normalized_row, generated_policy_text,
                   validation_status, validation_errors, review_status, reviewer_id,
                   created_by, updated_by, created_at, updated_at
               FROM cedar_policy_drafts "#,
            $tail
        )
    };
}

const DRAFT_SELECT_BY_ID: &str = draft_select!("WHERE id = $1");
pub(super) const DRAFT_SELECT_ALL: &str = draft_select!("ORDER BY updated_at DESC");
const DRAFT_FOR_UPDATE: &str = draft_select!("WHERE id = $1 FOR UPDATE");

// Serialize validation, submission and review against edits and other decisions.
// Ordinary reads never acquire a writer lock.
pub(super) async fn draft_for_transition(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<DraftRecord, PgCedarError> {
    read_draft(conn, id, DRAFT_FOR_UPDATE).await
}

pub(super) async fn draft_row_conn(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<DraftRecord, PgCedarError> {
    read_draft(conn, id, DRAFT_SELECT_BY_ID).await
}

async fn read_draft(
    conn: &mut PgConnection,
    id: Uuid,
    statement: &'static str,
) -> Result<DraftRecord, PgCedarError> {
    let row = sqlx::query(statement)
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| KernelError::not_found("draft was not found"))?;
    draft_from_row(&row)
}

pub(super) async fn blocks_json(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<serde_json::Value, PgCedarError> {
    let row = sqlx::query("SELECT blocks FROM cedar_policy_drafts WHERE id = $1 FOR UPDATE")
        .bind(id)
        .fetch_optional(conn)
        .await?
        .ok_or_else(|| KernelError::not_found("draft was not found"))?;
    Ok(row.try_get("blocks")?)
}

pub(super) fn draft_from_row(row: &sqlx::postgres::PgRow) -> Result<DraftRecord, PgCedarError> {
    Ok(DraftRecord {
        id: row.try_get("id")?,
        draft_key: row.try_get("draft_key")?,
        title: row.try_get("title")?,
        normalized_row: row.try_get("normalized_row")?,
        generated_policy_text: row.try_get("generated_policy_text")?,
        validation_status: row.try_get("validation_status")?,
        validation_errors: row.try_get("validation_errors")?,
        review_status: row.try_get("review_status")?,
        reviewer_id: row.try_get("reviewer_id")?,
        created_by: row.try_get("created_by")?,
        updated_by: row.try_get("updated_by")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
    })
}

// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{DRAFT_TARGET_TYPE, DraftRecord, PgCedarError, PgCedarPolicyStore};
use console_kernel_core::{KernelError, OrgId, UserId};
use console_platform_authz::cedar_pbac::actions::independent_people::{Refusal, refusal_in_tx};
use console_platform_db::with_org_conn;
use console_platform_request_context::current_org;
use sqlx::{PgConnection, Row};
use time::OffsetDateTime;
use uuid::Uuid;

/// Keep earlier editors' identities private. This fact belongs only to the
/// authenticated reader: true exactly when a review would refuse them for who
/// they are. It is never a substitute for the write-side check.
#[derive(Debug, serde::Serialize)]
pub struct DraftDetail {
    #[serde(flatten)]
    pub draft: DraftRecord,
    pub current_user_contributed: bool,
}

impl PgCedarPolicyStore {
    pub async fn draft_detail(
        &self,
        draft_id: Uuid,
        actor: UserId,
    ) -> Result<DraftDetail, PgCedarError> {
        let org = current_org().map_err(KernelError::from)?;
        // Not a read-only snapshot: resolving people locks their accounts for the check.
        with_org_conn::<_, _, PgCedarError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let draft = draft_row_conn(tx.as_mut(), draft_id).await?;
                let refusal = review_refusal(tx.as_mut(), org, &draft, actor).await?;
                Ok(DraftDetail {
                    draft,
                    current_user_contributed: refusal.is_some(),
                })
            })
        })
        .await
    }
}

// Edits and submissions append their audit event in the same transaction as
// the draft mutation. Retain those exclusions across reopenings. Mere reads,
// automatic validation and prior review decisions do not author policy content.
// Every contributing account is compared as a person, so a second account of a
// contributor is refused, and so is a pair whose people are not both known.
async fn review_refusal(
    conn: &mut PgConnection,
    org: OrgId,
    draft: &DraftRecord,
    reviewer: UserId,
) -> Result<Option<Refusal>, PgCedarError> {
    let contributors: Vec<Option<Uuid>> = sqlx::query_scalar(
        "SELECT account FROM unnest($4::uuid[]) AS account
         UNION
         SELECT actor FROM audit_events
         WHERE org_id = $1 AND target_type = $2 AND target_id = $3
           AND action IN ('cedar.draft.update', 'cedar.draft.submit')
         ORDER BY 1",
    )
    .bind(*org.as_uuid())
    .bind(DRAFT_TARGET_TYPE)
    .bind(draft.id.to_string())
    .bind([draft.created_by, draft.updated_by].as_slice())
    .fetch_all(&mut *conn)
    .await?;
    // Each comparison locks its two accounts. Lock them all first in one id order, as linking an
    // account does, or the pairs could deadlock with it. Starting setup over and destroying a voided
    // person's data lock several accounts in no fixed order, so those can still deadlock with this.
    let mut accounts: Vec<Uuid> = contributors.iter().flatten().copied().collect();
    accounts.push(*reviewer.as_uuid());
    sqlx::query("SELECT id FROM users WHERE org_id = $1 AND id = ANY($2) ORDER BY id FOR SHARE")
        .bind(*org.as_uuid())
        .bind(accounts)
        .execute(&mut *conn)
        .await?;
    for contributor in contributors {
        let refusal = refusal_in_tx(&mut *conn, contributor, *reviewer.as_uuid()).await;
        if refusal.is_some() {
            return Ok(refusal);
        }
    }
    Ok(None)
}

/// Call with the draft's row locked, so no edit or submission can add a contributor before the decision commits.
pub(super) async fn require_independent_reviewer(
    conn: &mut PgConnection,
    org: OrgId,
    draft: &DraftRecord,
    reviewer: UserId,
) -> Result<(), PgCedarError> {
    match review_refusal(conn, org, draft, reviewer).await? {
        None => Ok(()),
        Some(refusal) => Err(KernelError::forbidden(
            "a policy draft needs a reviewer known to be a different person from everyone who created, edited or submitted it",
        )
        .with_code(refusal.code(
            "governance.refuse.identity_unbound",
            "governance.refuse.same_person",
        ))
        .into()),
    }
}

/// A caller that names no version accepts the draft as it stands.
pub(super) fn require_version(
    current: &DraftRecord,
    expected: Option<OffsetDateTime>,
) -> Result<(), PgCedarError> {
    if expected.is_some_and(|expected| current.updated_at != expected) {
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

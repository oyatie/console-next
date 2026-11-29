// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn fetch_summary(
    conn: &mut sqlx::PgConnection,
    viewer_uuid: Uuid,
    notice_uuid: Uuid,
    include_progress: bool,
) -> Result<Option<NoticeSummary>, PgNoticeError> {
    // Composed purely from the SUMMARY_SELECT const — no request-derived
    // text — so AssertSqlSafe is sound.
    let sql = sqlx::AssertSqlSafe(format!("{SUMMARY_SELECT} WHERE n.id = $2"));
    let row = sqlx::query(sql)
        .bind(viewer_uuid)
        .bind(notice_uuid)
        .fetch_optional(conn)
        .await?;
    row.as_ref()
        .map(|row| summary_from_row(row, include_progress))
        .transpose()
}

pub(super) async fn require_summary(
    conn: &mut sqlx::PgConnection,
    viewer_uuid: Uuid,
    notice_uuid: Uuid,
    include_progress: bool,
) -> Result<NoticeSummary, PgNoticeError> {
    fetch_summary(conn, viewer_uuid, notice_uuid, include_progress)
        .await?
        .ok_or_else(|| KernelError::internal("notice vanished inside its own transaction").into())
}

pub(super) fn summary_from_row(
    row: &sqlx::postgres::PgRow,
    include_progress: bool,
) -> Result<NoticeSummary, PgNoticeError> {
    let branch_ids: Option<Vec<Uuid>> = row.try_get("audience_branch_ids")?;
    let branch_names: Option<Vec<String>> = row.try_get("audience_branch_names")?;
    let audience_branches = match (branch_ids, branch_names) {
        (Some(ids), Some(names)) => ids
            .into_iter()
            .zip(names)
            .map(|(id, name)| NoticeAudienceBranch {
                id: BranchId::from_uuid(id),
                name,
            })
            .collect(),
        _ => Vec::new(),
    };
    let my_receipt = if row.try_get::<bool, _>("my_is_recipient")? {
        Some(NoticeReceiptState {
            acknowledged_at: row.try_get("my_acknowledged_at")?,
        })
    } else {
        None
    };
    let progress = if include_progress {
        Some(NoticeProgress {
            total: row.try_get("progress_total")?,
            acknowledged: row.try_get("progress_acknowledged")?,
        })
    } else {
        None
    };
    Ok(NoticeSummary {
        updated_at: row.try_get("updated_at")?,
        predecessor_id: row
            .try_get::<Option<Uuid>, _>("predecessor_id")?
            .map(NoticeId::from_uuid),
        successor_id: row
            .try_get::<Option<Uuid>, _>("successor_id")?
            .map(NoticeId::from_uuid),
        change_reason: row.try_get("change_reason")?,
        correction_reason: row.try_get("correction_reason")?,
        id: NoticeId::from_uuid(row.try_get("id")?),
        code: row.try_get("code")?,
        author_user_id: UserId::from_uuid(row.try_get("author_user_id")?),
        title: row.try_get("title")?,
        body: row.try_get("body")?,
        status: row.try_get("status")?,
        lifecycle_status: row.try_get("lifecycle_status")?,
        published_at: row.try_get("published_at")?,
        created_at: row.try_get("created_at")?,
        category: row.try_get("category")?,
        audience_scope: row.try_get("audience_scope")?,
        audience_branches,
        my_receipt,
        progress,
    })
}

pub(super) fn branch_uuids(audience: &NoticeAudience) -> Vec<Uuid> {
    audience
        .branch_ids()
        .iter()
        .map(|branch| *branch.as_uuid())
        .collect()
}

/// Insert the audience rows for a draft. A branch id outside the caller's org
/// trips the composite `(branch_id, org_id)` FK (RLS keeps foreign rows
/// invisible anyway) and surfaces as fail-closed validation, not a 500.
pub(super) async fn insert_audience_rows(
    conn: &mut sqlx::PgConnection,
    org_uuid: Uuid,
    notice_uuid: Uuid,
    branch_uuids: &[Uuid],
) -> Result<(), PgNoticeError> {
    if branch_uuids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        r"
        INSERT INTO notice_audience_branches (org_id, notice_id, branch_id)
        SELECT $1, $2, unnest($3::uuid[])
        ",
    )
    .bind(org_uuid)
    .bind(notice_uuid)
    .bind(branch_uuids)
    .execute(conn)
    .await
    .map_err(|err| -> PgNoticeError {
        match &err {
            sqlx::Error::Database(db) if db.code().as_deref() == Some("23503") => {
                PgNoticeError::Domain(KernelError::validation(
                    "audience branch does not belong to this organization",
                ))
            }
            _ => err.into(),
        }
    })?;
    Ok(())
}

// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

fn validate_correction(previous: Option<Uuid>, reason: Option<&str>) -> Result<(), RestError> {
    match (previous, reason) {
        (None, None) => Ok(()),
        (Some(_), Some(reason)) if (1..=1000).contains(&reason.trim().chars().count()) => Ok(()),
        _ => Err(RestError::kernel(KernelError::validation(
            "a correction requires its predecessor and a reason of at most 1000 characters",
        ))),
    }
}
pub(super) async fn create_diagnostic(
    State(state): State<ConsultingRestState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<CreateDiagnostic>,
) -> Result<(StatusCode, Json<Diagnostic>), RestError> {
    let actor = principal(&state, &headers).await?;
    require(&actor, true)?;
    validate_correction(body.supersedes_id, body.correction_reason.as_deref())?;
    required(&body.summary, "summary")?;
    let org = current_org().map_err(rest_error_from_request_context)?;
    let actor_id = *actor.user_id.as_uuid();
    let item = with_audits(&state.pool, org, |tx| Box::pin(async move {
        if body.supersedes_id.is_some() { lock_revision_chain(tx, id).await?; }
        ensure_writable_engagement(tx, id).await?;
        require_reference_kind(tx, body.document_id, "DOCUMENT").await?;
        if let Some(previous) = body.supersedes_id {
            let current: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM consulting_diagnostics item WHERE item.id=$1 AND item.engagement_id=$2 AND NOT EXISTS(SELECT 1 FROM consulting_diagnostics newer WHERE newer.supersedes_id=item.id))")
                .bind(previous).bind(id).fetch_one(tx.as_mut()).await?;
            if !current { return Err(DbError::Sqlx(sqlx::Error::Protocol("the record has changed or is unavailable".into()))); }
        }
        let row = sqlx::query("INSERT INTO consulting_diagnostics (org_id, engagement_id, summary, document_id, created_by,supersedes_id,correction_reason) VALUES ($1,$2,$3,$4,$5,$6,$7) RETURNING id, summary, document_id, created_at,supersedes_id,correction_reason")
            .bind(*org.as_uuid()).bind(id).bind(body.summary.trim()).bind(body.document_id).bind(actor_id).bind(body.supersedes_id).bind(body.correction_reason.as_deref().map(str::trim))
            .fetch_one(tx.as_mut()).await?;
        let engagement_version = revision_version(tx, id, body.supersedes_id).await?;
        let audit = insert_history(
            tx,
            *org.as_uuid(),
            id,
            actor_id,
            if body.supersedes_id.is_some() { "diagnostic.corrected" } else { "diagnostic.recorded" },
            None,
            None,
            engagement_version,
            serde_json::json!({"supersedes_id":body.supersedes_id,"reason":body.correction_reason,"diagnostic_id": row.try_get::<Uuid, _>("id")?}),
        ).await?;
        let item = diagnostic(&row).map_err(DbError::from)?;
        Ok((item, vec![audit]))
    })).await.map_err(RestError::conflict_or_db)?;
    Ok((StatusCode::CREATED, Json(item)))
}

pub(super) async fn create_finding(
    State(state): State<ConsultingRestState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<CreateFinding>,
) -> Result<(StatusCode, Json<Finding>), RestError> {
    let actor = principal(&state, &headers).await?;
    require(&actor, true)?;
    validate_correction(body.supersedes_id, body.correction_reason.as_deref())?;
    required(&body.statement, "statement")?;
    let org = current_org().map_err(rest_error_from_request_context)?;
    let actor_id = *actor.user_id.as_uuid();
    let item = with_audits(&state.pool, org, |tx| Box::pin(async move {
        lock_revision_chain(tx, id).await?;
        ensure_writable_engagement(tx, id).await?;
        require_reference_kind(tx, Some(body.evidence_id), "EVIDENCE").await?;
        require_reference_kind(tx, body.document_id, "DOCUMENT").await?;
        let exists: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM consulting_diagnostics d WHERE d.id=$1 AND d.engagement_id=$2 AND NOT EXISTS(SELECT 1 FROM consulting_diagnostics newer WHERE newer.supersedes_id=d.id))")
            .bind(body.diagnostic_id).bind(id).fetch_one(tx.as_mut()).await?;
        if !exists {
            return Err(DbError::Sqlx(sqlx::Error::RowNotFound));
        }
        if let Some(previous) = body.supersedes_id {
            let current: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM consulting_findings item WHERE item.id=$1 AND item.engagement_id=$2 AND NOT EXISTS(SELECT 1 FROM consulting_findings newer WHERE newer.supersedes_id=item.id))")
                .bind(previous).bind(id).fetch_one(tx.as_mut()).await?;
            if !current { return Err(DbError::Sqlx(sqlx::Error::Protocol("the record has changed or is unavailable".into()))); }
        }
        let row = sqlx::query("INSERT INTO consulting_findings (org_id,engagement_id,diagnostic_id,statement,evidence_id,document_id,created_by,supersedes_id,correction_reason) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING id,diagnostic_id,statement,evidence_id,document_id,created_at,supersedes_id,correction_reason")
            .bind(*org.as_uuid()).bind(id).bind(body.diagnostic_id).bind(body.statement.trim())
            .bind(body.evidence_id).bind(body.document_id).bind(actor_id).bind(body.supersedes_id).bind(body.correction_reason.as_deref().map(str::trim))
            .fetch_one(tx.as_mut()).await?;
        let engagement_version = revision_version(tx, id, body.supersedes_id).await?;
        let audit = insert_history(
            tx,
            *org.as_uuid(),
            id,
            actor_id,
            if body.supersedes_id.is_some() { "finding.corrected" } else { "finding.recorded" },
            None,
            None,
            engagement_version,
            serde_json::json!({
                "supersedes_id":body.supersedes_id,"reason":body.correction_reason,"finding_id": row.try_get::<Uuid, _>("id")?,
                "evidence_id": body.evidence_id,
            }),
        ).await?;
        let item = finding(&row).map_err(DbError::from)?;
        Ok((item, vec![audit]))
    })).await.map_err(RestError::conflict_or_db)?;
    Ok((StatusCode::CREATED, Json(item)))
}

async fn revision_version(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    id: Uuid,
    previous: Option<Uuid>,
) -> Result<i64, DbError> {
    if previous.is_none() {
        return version(tx, id).await;
    }
    Ok(sqlx::query_scalar("UPDATE consulting_engagements SET version=version+1,updated_at=now() WHERE id=$1 RETURNING version")
        .bind(id).fetch_one(tx.as_mut()).await?)
}

/// A replacement and a new downstream reference must agree on which revision is current.
pub(super) async fn lock_revision_chain(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<(), DbError> {
    sqlx::query("SELECT id FROM consulting_engagements WHERE id=$1 FOR UPDATE")
        .bind(id)
        .fetch_one(tx.as_mut())
        .await?;
    Ok(())
}

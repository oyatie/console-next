// SPDX-License-Identifier: LicenseRef-Proprietary
//! Single approval document read: the same admission as the inbox, plus the
//! body, revision, snapshot fingerprint, and actions the viewer may take now.
use super::*;
use console_orgchange_adapter_postgres::access_move_facts_in_tx;
use console_platform_authz::cedar_pbac::actions::approval_document_read;
use console_settings_domain::code_lists::{NOTE_MAX_CHARS, ReasonDomain};
use serde_json::json;
use sha2::{Digest, Sha256};

/// Maximum opinion length. An approval opinion shares the org-change step's
/// memo with a rejection's note, so neither is ever dropped.
pub(super) const OPINION_MAX: usize = 2000 - NOTE_MAX_CHARS - 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SourceKey {
    OrgChange(Uuid),
    PayrollRun(Uuid),
}

/// A document as its viewer reads it, with what a decision on it needs.
pub(super) struct Loaded {
    pub document: Value,
    /// Source optimistic-concurrency token (passed to the source command).
    pub version: String,
    /// The step awaiting a decision, only where the viewer is offered one.
    pub step: Option<Uuid>,
    /// Real persisted step id to bind optimistically on decision (`None` for fallback synthetic steps).
    pub expected_step_id: Option<Uuid>,
    /// Whether approving this document requires a fresh passkey step-up assertion.
    pub step_up_required: bool,
    /// Offered to the only holder, who approves on a recorded exception: the consent the
    /// passkey binds.
    pub sole_holder: Option<Value>,
}

/// The source record an approval id names (`org_change:<uuid>` or `payroll_run:<uuid>`).
pub(super) fn source_key(key: &str) -> Option<SourceKey> {
    if let Some(raw) = key.strip_prefix("org_change:") {
        return Uuid::parse_str(raw).ok().map(SourceKey::OrgChange);
    }
    if let Some(raw) = key.strip_prefix("payroll_run:") {
        return Uuid::parse_str(raw).ok().map(SourceKey::PayrollRun);
    }
    None
}

pub(super) async fn get(
    State(state): State<Approvals>,
    Extension(principal): Extension<Principal>,
    Path(key): Path<String>,
) -> Result<Json<Value>, InboxError> {
    if let Some(id) = leave::key(&key) {
        let store = state.leave.as_ref().ok_or_else(missing)?;
        let opened = leave_document::open(store, &principal, id).await?;
        return Ok(Json(opened.ok_or_else(missing)?.document));
    }
    let Some(target) = source_key(&key) else {
        return Err(missing().into());
    };
    let returns = state.org_changes.releases().returns;
    let loaded = console_platform_db::with_org_locking_snapshot::<_, _, crate::error::AppError>(
        &state.pool,
        principal.org_id,
        move |tx| Box::pin(async move { Ok(read(tx, &principal, target, returns).await) }),
    )
    .await
    .map_err(db)??;
    Ok(Json(loaded.ok_or_else(missing)?.document))
}

pub(super) async fn read(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    p: &Principal,
    target: SourceKey,
    returns_released: bool,
) -> Result<Option<Loaded>, KernelError> {
    match target {
        SourceKey::OrgChange(id) => read_org_change(tx, p, id, returns_released).await,
        SourceKey::PayrollRun(id) => payroll_run_detail::read(tx, p, id, returns_released).await,
    }
}

async fn read_org_change(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    p: &Principal,
    id: Uuid,
    returns_released: bool,
) -> Result<Option<Loaded>, KernelError> {
    let membership =
        org_change::visible(tx, p, org_change::StepDecisionScope::Document(id)).await?;
    let matched = membership.into_iter().find(|row| row.id == id);
    let org = p.org_id.to_string();
    if !approval_document_read::decide(&p.user_id.to_string(), &org, &org, matched.is_some())
        .map_err(db)?
    {
        return Ok(None);
    }
    let Some(visible_row) = matched else {
        return Ok(None);
    };
    let tenant_read = visible_row.tenant_read;
    let Some(found) = org_change::read_one(tx, p, visible_row).await? else {
        return Ok(None);
    };
    let mut document = found.document;
    let (source, revision, proposal): (Value, i64, Value) = sqlx::query_as(
        "SELECT jsonb_build_object('request',to_jsonb(r),'steps', \
           (SELECT jsonb_agg(to_jsonb(s) ORDER BY s.round, s.step_order) \
            FROM org_change_approval_steps s WHERE s.org_id=r.org_id AND s.request_id=r.id)), \
         (SELECT count(*)+1 FROM org_change_events e WHERE e.org_id=r.org_id AND e.request_id=r.id), r.proposal \
         FROM org_change_requests r WHERE r.org_id=$1 AND r.id=$2",
    )
    .bind(p.org_id.as_uuid())
    .bind(id)
    .fetch_one(tx.as_mut())
    .await
    .map_err(db)?;
    let names: Value = sqlx::query_scalar(
        "WITH refs AS (SELECT DISTINCT f.value FROM jsonb_array_elements($2::jsonb) op \
           CROSS JOIN LATERAL jsonb_each_text(op) f \
           WHERE f.key IN ('orgUnitId','parentId','fromOrgUnit','toOrgUnit','mergedInto')) \
         SELECT coalesce(jsonb_object_agg(u.id,latest.attributes->>'name'),'{}'::jsonb) \
         FROM org_units u JOIN refs ON u.id::text=refs.value \
         JOIN LATERAL (SELECT attributes FROM org_unit_revisions r \
           WHERE r.org_id=u.org_id AND r.org_unit_id=u.id ORDER BY r.version DESC LIMIT 1) latest ON true \
         WHERE u.org_id=$1 AND latest.attributes->>'name' IS NOT NULL",
    )
    .bind(p.org_id.as_uuid())
    .bind(&proposal)
    .fetch_one(tx.as_mut())
    .await
    .map_err(db)?;
    document["proposal_names"] = names;
    let access = access_move_facts_in_tx(tx, p.org_id, id).await;
    let mut access = access.map_err(db)?;
    document["access_moves"] = json!(access);
    let mut facts = document.clone();
    conceal_participants(&mut facts, Uuid::nil(), false);
    facts["box"] = Value::Null;
    facts["decision_refusal"] = Value::Null;
    facts["delegated_from"] = Value::Null;
    let fingerprint = hex::encode(Sha256::digest(
        json!([source, facts, revision]).to_string().as_bytes(),
    ));
    document["body"] = json!([]);
    document["proposal"] = proposal;
    document["revision"] = json!(revision);
    document["fingerprint"] = json!(fingerprint);
    // The concurrency token must be identical for every viewer.
    conceal_participants(&mut document, *p.user_id.as_uuid(), !tenant_read);
    if !tenant_read {
        access.iter_mut().for_each(|a| a.account_name = None);
        document["access_moves"] = json!(access);
    }

    let step_up_required = document["step_up_required"].as_bool().unwrap_or(false);
    let route = document["route"].as_array().cloned().unwrap_or_default();
    let offered = document["box"] == "pending"
        && document["decision_refusal"].is_null()
        && document["status"]["key"] == "IN_APPROVAL";
    let step = route
        .iter()
        .find(|step| step["state"] == "current")
        .and_then(|step| step["id"].as_str())
        .and_then(|id| Uuid::parse_str(id).ok())
        .filter(|_| offered);
    let undecided = route
        .iter()
        .filter(|step| step["state"] == "current" || step["state"] == "waiting")
        .count();
    document["consequence"] = json!(match step {
        Some(_) if undecided == 1 => "final",
        Some(_) => "next_step",
        None => "",
    });
    document["opinion_max"] = json!(if step.is_some() { OPINION_MAX } else { 0 });
    let allow_ret = returns_released && org_change::allow_return_in_tx(tx, p.org_id).await?;
    document["my_actions"] = if step.is_some() {
        if allow_ret {
            json!({
                "kind": "approve",
                "step_up_required": step_up_required,
                "reject": { "consequence": "request_ends", "reason_domain": ReasonDomain::OrgChangeReject.as_str() },
                "return": { "consequence": "back_to_drafter", "reason_domain": ReasonDomain::ApprovalReturn.as_str() },
            })
        } else {
            json!({
                "kind": "approve",
                "step_up_required": step_up_required,
                "reject": { "consequence": "request_ends", "reason_domain": ReasonDomain::OrgChangeReject.as_str() },
            })
        }
    } else {
        json!({ "kind": "none" })
    };
    let changed: OffsetDateTime = sqlx::query_scalar(
        "SELECT greatest(r.updated_at, max(s.decided_at)) FROM org_change_requests r \
         LEFT JOIN org_change_approval_steps s ON s.request_id=r.id \
         WHERE r.org_id=$1 AND r.id=$2 GROUP BY r.updated_at",
    )
    .bind(p.org_id.as_uuid())
    .bind(id)
    .fetch_one(tx.as_mut())
    .await
    .map_err(db)?;
    Ok(Some(Loaded {
        document,
        version: console_orgchange_domain::decision_version(changed, None),
        step,
        expected_step_id: step,
        step_up_required,
        sole_holder: None,
    }))
}

pub(super) fn missing() -> KernelError {
    KernelError::not_found("approval document not found")
}

/// Drops the per-viewer step marks and, when `conceal`, the participants a viewer without
/// tenant-wide read may not look up. What names the viewer stays: their own request, their
/// own delegator (`delegated_from`) and the steps they hold or decided.
pub(super) fn conceal_participants(document: &mut Value, viewer: Uuid, conceal: bool) {
    let viewer_id = json!(viewer);
    if conceal && document["requester"]["id"] != viewer_id {
        document["requester"] = json!({"id": Uuid::nil(), "name": ""});
    }
    for step in document["route"].as_array_mut().into_iter().flatten() {
        let Some(fields) = step.as_object_mut() else {
            continue;
        };
        let own = fields.remove("viewer_step").is_some();
        if !conceal || own {
            continue;
        }
        fields.insert("assignee".to_owned(), json!(""));
        if fields
            .get("acted_as_delegate_for")
            .is_some_and(|by| by["id"] != viewer_id)
        {
            fields.remove("acted_as_delegate_for");
        }
    }
}

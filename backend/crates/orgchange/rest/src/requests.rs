use crate::*;
use console_platform_request_context::audit_context::access_log::AccessRecord;

pub(crate) async fn create(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Json(b): Json<CreateOrgChangeRequest>,
) -> Result<(StatusCode, Json<serde_json::Value>), RestError> {
    let p = principal(&s, &h).await?;
    let key = idem_header(&h)?;
    let fingerprint_input = serde_json::to_value(&b)
        .map_err(|_| RestError::kernel(KernelError::validation("request body is not canonical")))?;
    let (detail, replayed) = s
        .store
        .create(
            p.user_id,
            CreateOrgChange {
                kind: b.kind,
                target: b.target,
                effective_date: b.effective_date,
                reason: b.reason,
                proposal: b.proposal,
                supersedes_id: b.supersedes_id,
                idempotency_key: key,
                fingerprint_input,
            },
        )
        .await
        .map_err(RestError::store)?;
    let status = if replayed {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    let body = serde_json::to_value(&detail)
        .map_err(|_| RestError::internal("response serialization failed"))?;
    Ok((status, Json(body)))
}

pub(crate) async fn list(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Query(q): Query<ListQuery>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    allow_read(&p)?;
    let statuses = q
        .status
        .as_deref()
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(OrgChangeStatus::from_db)
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()
        .map_err(|_| RestError::kernel(KernelError::validation("unknown status filter")))?
        .unwrap_or_default();
    let kind = q
        .kind
        .as_deref()
        .map(OrgChangeKind::from_db)
        .transpose()
        .map_err(|_| RestError::kernel(KernelError::validation("unknown kind filter")))?;
    let (effective_from, effective_to) = match crate::filters::effective_dates(&q) {
        Ok(dates) => dates,
        Err(error) => {
            s.store
                .record_date_filter_refusal(p.user_id)
                .await
                .map_err(RestError::store)?;
            return Err(RestError::kernel(error));
        }
    };
    let page = s
        .store
        .list(ListFilter {
            target_ref: q.target_ref,
            statuses,
            kind,
            drafted_by: q.drafted_by,
            effective_from,
            effective_to,
            limit: q.limit,
            offset: q.offset,
            confined_to: confined(&p).then_some(p.user_id),
        })
        .await
        .map_err(RestError::store)?;
    let users: Vec<_> = page.items.iter().map(|item| item.drafted_by).collect();
    access_log::record(
        &s,
        &p,
        AccessRecord {
            action: "org_change.list_read",
            target_type: "org_change",
            target_id: "query".into(),
            subject_ids: &[],
            reader_subject: None,
            details: json!({"row_count": page.items.len()}),
        },
        &users,
    )
    .await?;
    respond(&page)
}

pub(crate) async fn detail(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    allow_read(&p)?;
    let detail = s
        .store
        .get_for_viewer(p.user_id, id, confined(&p))
        .await
        .map_err(RestError::store)?;
    access_log::detail(&s, &p, &detail).await?;
    respond(&detail)
}

/// A request beyond a confined caller's read grants answers as a missing one,
/// before a door that acts on it can disclose its state.
async fn reveal(s: &OrgChangeRestState, p: &Principal, id: Uuid) -> Result<(), RestError> {
    if confined(p) {
        s.store
            .get_for_viewer(p.user_id, id, true)
            .await
            .map_err(RestError::store)?;
    }
    Ok(())
}

pub(crate) async fn update_draft(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<UpdateOrgChangeDraftRequest>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    respond(
        &s.store
            .update_draft(
                p.user_id,
                id,
                DraftPatch {
                    kind: b.kind,
                    effective_date: b.effective_date,
                    reason: b.reason,
                    proposal: b.proposal,
                    expected_version: b.expected_version,
                },
            )
            .await
            .map_err(RestError::store)?,
    )
}

pub(crate) async fn preflight(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    respond(
        &s.store
            .preflight(p.user_id, id)
            .await
            .map_err(RestError::store)?,
    )
}

pub(crate) async fn submit(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    respond(
        &s.store
            .submit(p.user_id, id)
            .await
            .map_err(RestError::store)?,
    )
}

pub(crate) async fn decide(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path((id, step_id)): Path<(Uuid, Uuid)>,
    Json(b): Json<OrgChangeDecisionRequest>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    let approved = matches!(b.decision, WireDecision::Approved);
    let returned = matches!(b.decision, WireDecision::Returned);
    respond(
        &decide_step_as(
            &s.store,
            &p,
            id,
            step_id,
            console_orgchange_domain::StepDecisionCommand {
                approved,
                returned,
                memo: b.memo,
                expected_version: b.expected_version,
                through_step: b.through_step,
                step_up: b.step_up,
                reason_code: b.reason_code,
                step_up_verified: false,
                sole_holder_acknowledged: b.sole_holder_acknowledged,
            },
        )
        .await?,
    )
}

pub(crate) async fn effectuate(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    // Under approval.policy.org_structure = none (decisions #26) a drafter
    // applies their own change on its effective date; the store decides in-tx.
    let holds_apply = allow_apply(&p).is_ok();
    if !holds_apply {
        allow_draft(&p)?;
    }
    reveal(&s, &p, id).await?;
    respond(
        &s.store
            .effectuate(p.user_id, id, holds_apply)
            .await
            .map_err(RestError::store)?,
    )
}

pub(crate) async fn complete_settlement(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path((id, item_id)): Path<(Uuid, Uuid)>,
    Json(b): Json<CompleteSettlementItemRequest>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    allow_apply(&p)?;
    reveal(&s, &p, id).await?;
    respond(
        &s.store
            .complete_settlement_item(p.user_id, id, item_id, b.memo)
            .await
            .map_err(RestError::store)?,
    )
}

pub(crate) async fn archive(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    allow_apply(&p)?;
    reveal(&s, &p, id).await?;
    respond(
        &s.store
            .archive(p.user_id, id)
            .await
            .map_err(RestError::store)?,
    )
}

pub(crate) async fn cancel(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<CancelOrgChangeRequest>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    respond(
        &s.store
            .cancel(p.user_id, id, b.reason)
            .await
            .map_err(RestError::store)?,
    )
}

pub(crate) async fn org_entities(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    allow_read(&p)?;
    respond(
        &s.store
            .org_entities(p.user_id)
            .await
            .map_err(RestError::store)?,
    )
}

pub(crate) async fn list_visible_org_entities(
    state: &OrgChangeRestState,
    headers: &HeaderMap,
) -> Result<Vec<VisibleOrgEntity>, RestError> {
    let principal = principal(state, headers).await?;
    allow_read(&principal)?;
    let entities = state
        .store
        .org_entities(principal.user_id)
        .await
        .map_err(RestError::store)?;
    Ok(entities
        .into_iter()
        .map(|entity| VisibleOrgEntity {
            org_id: entity.org_id.to_string(),
            slug: entity.slug,
            name: entity.name,
            status: entity.status,
        })
        .collect())
}

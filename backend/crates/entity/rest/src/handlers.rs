//! Handlers: resolve the principal, authorize, call the store, map errors.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use console_entity_application::{
    AsOfQuery, AssignEntity, BindAssignment, CloseCorrection, CloseLegalEntity, CloseWithdrawal,
    CreateWorkplace, EntityRoles, LegalEntityRevision, LegalEntityView, MapCompanyText,
    RegistrationRevision, RegistrationStatusInput, SettleNameReview, Target, VoidRecord,
    WorkplaceRevision,
};
use serde::Deserialize;
use serde_json::json;
use uuid::Uuid;

use crate::EntityRestState;
use crate::auth::{Gate, Need, actor, manager, read_gate, tenant_people_writer, writer};
use crate::error::RestError;
use crate::org_setup::port;

type Result<T> = std::result::Result<T, RestError>;

fn created<T: serde::Serialize>(value: T) -> Response {
    (StatusCode::CREATED, Json(value)).into_response()
}

/// Each record's verbs for this reader: the legal entity and each workplace it shows.
pub(crate) fn mark(gate: &Gate, e: &mut LegalEntityView) {
    e.can_manage = !e.read.read_only && gate.may(&[e.id]);
    for w in &mut e.workplaces {
        w.can_manage = !w.read.read_only && gate.may(&[e.id, w.id]);
    }
}

pub(crate) async fn list_entities(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Query(q): Query<AsOfQuery>,
) -> Result<Response> {
    let (a, personal, gate) = read_gate(&s, &h, Need::Read, Target::Tenant).await?;
    let mut items = s
        .store
        .list_entities_at(
            &a,
            personal,
            crate::asof::validated(&s, &a, q.parse()).await?,
        )
        .await?;
    items.iter_mut().for_each(|e| {
        mark(&gate, e);
        crate::checks::mark_availability(&s, e);
    });
    let access = crate::access_log::event(
        &gate.principal,
        "legal_entity.list_read",
        "query".into(),
        &crate::access_log::subjects(&items),
    )?;
    crate::access_log::record(&s, access).await?;
    Ok(Json(json!({ "items": items })).into_response())
}

pub(crate) async fn get_entity(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<AsOfQuery>,
) -> Result<Response> {
    let (a, personal, gate) = read_gate(&s, &h, Need::Read, Target::Entity(id)).await?;
    let mut e = s
        .store
        .get_entity_at(
            &a,
            id,
            personal,
            crate::asof::validated(&s, &a, q.parse()).await?,
        )
        .await?;
    mark(&gate, &mut e);
    crate::checks::mark_availability(&s, &mut e);
    let access = crate::access_log::event(
        &gate.principal,
        "legal_entity.read",
        id.to_string(),
        &crate::access_log::subjects(std::slice::from_ref(&e)),
    )?;
    crate::access_log::record(&s, access).await?;
    Ok(Json(e).into_response())
}

pub(crate) async fn revise_entity(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<LegalEntityRevision>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Entity(id)).await?;
    Ok(Json(s.store.revise_entity(&a, id, b).await?).into_response())
}

pub(crate) async fn set_roles(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<EntityRoles>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Entity(id)).await?;
    Ok(Json(s.store.set_entity_roles(&a, id, b).await?).into_response())
}

/// Settle a one-time legal entity name review (20261013153646645): keep the name, or take the
/// trade name by correction.
pub(crate) async fn settle_name_review(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path((id, review)): Path<(Uuid, Uuid)>,
    Json(b): Json<SettleNameReview>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Entity(id)).await?;
    Ok(Json(s.store.settle_name_review(&a, id, review, b).await?).into_response())
}

pub(crate) async fn void_entity(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<VoidRecord>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Entity(id)).await?;
    s.store.void_entity(&a, id, b, port(&s)?).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

/// MR-15: dissolution or business closure; its open workplaces and business registrations
/// close with it.
pub(crate) async fn close_entity(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<CloseLegalEntity>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Entity(id)).await?;
    Ok(Json(s.store.close_entity(&a, id, b, port(&s)?).await?).into_response())
}

/// catalog company-19: correct a closed legal entity's end date / end reason (never reopens).
pub(crate) async fn correct_close(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<CloseCorrection>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Entity(id)).await?;
    Ok(Json(s.store.correct_close(&a, id, b).await?).into_response())
}

/// UX-R3 company-15: withdraw a closed legal entity's close (close withdrawn); what closed
/// with it reopens.
pub(crate) async fn withdraw_close(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<CloseWithdrawal>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Entity(id)).await?;
    Ok(Json(s.store.withdraw_close(&a, id, b, port(&s)?).await?).into_response())
}

#[derive(Debug, Deserialize)]
pub(crate) struct ReviseRegistrationBody {
    #[serde(flatten)]
    pub(crate) rev: RegistrationRevision,
    #[serde(flatten)]
    pub(crate) status: RegistrationStatusInput,
}

pub(crate) async fn void_registration(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<VoidRecord>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Registration(id)).await?;
    s.store.void_registration(&a, id, b).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub(crate) async fn create_workplace(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<CreateWorkplace>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Entity(id)).await?;
    Ok(created(
        s.store
            .create_workplace_with_references(&a, id, b, port(&s)?, Some(resolve_workplace_reason))
            .await?,
    ))
}

pub(crate) async fn revise_workplace(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<WorkplaceRevision>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Workplace(id)).await?;
    Ok(Json(
        s.store
            .revise_workplace_with_references(&a, id, b, port(&s)?, Some(resolve_workplace_reason))
            .await?,
    )
    .into_response())
}

pub(crate) async fn void_workplace(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<VoidRecord>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Workplace(id)).await?;
    s.store.void_workplace(&a, id, b, port(&s)?).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub(crate) async fn org_structure(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Query(q): Query<AsOfQuery>,
) -> Result<Response> {
    let (a, _, gate) = read_gate(&s, &h, Need::Read, Target::Tenant).await?;
    let tree = s
        .store
        .org_structure_at(&a, crate::asof::validated(&s, &a, q.parse()).await?)
        .await?;
    let mut nodes: Vec<_> = tree.entities.iter().chain(&tree.unplaced).collect();
    let mut subjects = Vec::new();
    while let Some(node) = nodes.pop() {
        subjects.extend(node.head.as_ref().map(|head| head.employee_id));
        nodes.extend(&node.children);
    }
    console_platform_request_context::audit_context::access_log::record_person_access(
        s.store.pool(),
        &gate.principal,
        console_platform_request_context::audit_context::access_log::AccessRecord {
            action: "org_structure.read",
            target_type: "org_structure",
            target_id: "query".into(),
            subject_ids: &subjects,
            reader_subject: None,
            details: json!({}),
        },
        &[],
    )
    .await
    .map_err(|_| {
        console_entity_domain::Refusal::new(
            console_kernel_core::ErrorKind::Unavailable,
            "unavailable",
            "org structure access record could not be recorded",
        )
    })?;
    Ok(Json(tree).into_response())
}

pub(crate) async fn bind_assignment(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Json(b): Json<BindAssignment>,
) -> Result<Response> {
    let a = writer(&s, &h, Need::People).await?;
    Ok(created(s.store.bind_assignment(&a, b).await?))
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct AssignmentsQuery {
    employee_id: Uuid,
}

pub(crate) async fn list_assignments(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    axum::extract::Query(q): axum::extract::Query<AssignmentsQuery>,
) -> Result<Response> {
    // Two ids and dates, nothing personal: readable by whoever reads the entities.
    let (a, _) = actor(&s, &h, Need::Read, Target::Tenant).await?;
    Ok(
        Json(json!({ "items": s.store.list_assignments(&a, q.employee_id).await? }))
            .into_response(),
    )
}

pub(crate) async fn unmapped_companies(
    State(s): State<EntityRestState>,
    h: HeaderMap,
) -> Result<Response> {
    let (a, _) = actor(&s, &h, Need::People, Target::Tenant).await?;
    Ok(Json(json!({ "items": s.store.unmapped_companies(&a).await? })).into_response())
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct AssignEntityCountQuery {
    legal_entity_id: Option<Uuid>,
}

/// How many the one-click assign would place now: what its button promises.
pub(crate) async fn assign_entity_count(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Query(q): Query<AssignEntityCountQuery>,
) -> Result<Response> {
    let a = crate::auth::tenant_people(&s, &h).await?;
    let placed = s.store.assign_entity_count(&a, q.legal_entity_id).await?;
    Ok(Json(json!({ "placed": placed })).into_response())
}

pub(crate) async fn assign_entity(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Json(b): Json<AssignEntity>,
) -> Result<Response> {
    let a = tenant_people_writer(&s, &h).await?;
    Ok(Json(json!({ "placed": s.store.assign_entity(&a, b).await? })).into_response())
}

pub(crate) async fn map_company(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Json(b): Json<MapCompanyText>,
) -> Result<Response> {
    let a = writer(&s, &h, Need::People).await?;
    Ok(Json(json!({ "mapped": s.store.map_company_text(&a, b).await? })).into_response())
}

#[path = "workplace_reference.rs"]
mod workplace_reference;
pub(crate) use workplace_reference::resolve_workplace_reason;

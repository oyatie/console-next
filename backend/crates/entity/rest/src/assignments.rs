// SPDX-License-Identifier: LicenseRef-Proprietary
//! Placements: one person's binding to a legal entity and workplace, its history, and the
//! tenant-wide company-text cleanup and one-click assign.

use axum::Json;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::{IntoResponse, Response};
use console_entity_application::{AssignEntity, BindAssignment, MapCompanyText, Target};
use serde_json::json;
use uuid::Uuid;

use super::{Result, created};
use crate::EntityRestState;
use crate::auth::{
    Need, actor, placement_writer, read_gate, tenant_people_writer, whole_tenant, writer,
};

pub(crate) async fn bind_assignment(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Json(b): Json<BindAssignment>,
) -> Result<Response> {
    let a = placement_writer(&s, &h, b.employee_id, b.legal_entity_id, b.workplace_id).await?;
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
    // Ids, dates and the entity list's own names, nothing personal: readable by whoever reads the entities.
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
    let (a, _, gate) = read_gate(&s, &h, Need::People, Target::Tenant).await?;
    // Company texts and their headcounts span the tenant, as the mapping that clears them does.
    let a = whole_tenant(a, &gate.principal, Need::People)?;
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

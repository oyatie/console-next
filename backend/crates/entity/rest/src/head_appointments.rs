// SPDX-License-Identifier: LicenseRef-Proprietary
//! REST endpoints for dated org-unit and workplace head appointments and history.

use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use console_entity_application::{AppointHeadRequest, EndHeadRequest, Target};
use console_entity_domain::head_appointments::{HeadRole, HeadTargetKind, parse_optional_date};
use serde::Deserialize;
use uuid::Uuid;

use crate::EntityRestState;
use crate::auth::{manager, record_reader, unit_manager, unit_reader};
use crate::error::RestError;

pub const ORG_UNIT_HEADS_PATH: &str = "/api/v1/org-units/{id}/heads";
pub const WORKPLACE_HEADS_PATH: &str = "/api/v1/workplaces/{workplaceId}/heads";
pub const ORG_HEAD_END_PATH: &str = "/api/v1/org-heads/{appointmentId}/end";

type Result<T> = std::result::Result<T, RestError>;

#[derive(Debug, Default, Deserialize)]
pub(crate) struct HeadListQuery {
    #[serde(default)]
    as_of: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct AppointHeadBody {
    pub employee_id: Uuid,
    pub head_role: HeadRole,
    #[serde(default)]
    pub valid_from: Option<String>,
    #[serde(default)]
    pub valid_to: Option<String>,
    #[serde(default)]
    pub acting_for_appointment_id: Option<Uuid>,
    #[serde(default)]
    pub note: Option<String>,
}

impl From<AppointHeadBody> for AppointHeadRequest {
    fn from(b: AppointHeadBody) -> Self {
        Self {
            employee_id: b.employee_id,
            head_role: b.head_role,
            valid_from: b.valid_from,
            valid_to: b.valid_to,
            acting_for_appointment_id: b.acting_for_appointment_id,
            note: b.note,
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct EndHeadBody {
    #[serde(default)]
    pub valid_to: Option<String>,
}

impl From<EndHeadBody> for EndHeadRequest {
    fn from(b: EndHeadBody) -> Self {
        Self {
            valid_to: b.valid_to,
        }
    }
}

pub(crate) fn routes() -> Router<EntityRestState> {
    Router::new()
        .route(
            ORG_UNIT_HEADS_PATH,
            get(list_org_unit_heads).post(appoint_org_unit_head),
        )
        .route(
            WORKPLACE_HEADS_PATH,
            get(list_workplace_heads).post(appoint_workplace_head),
        )
        .route(ORG_HEAD_END_PATH, post(end_head))
}

pub(crate) async fn list_org_unit_heads(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<HeadListQuery>,
) -> Result<Response> {
    let (a, personal) = unit_reader(&s, &h).await?;
    let as_of = parse_optional_date("as_of", q.as_of.as_deref())?;
    let list = s
        .store
        .list_head_appointments(&a, HeadTargetKind::OrgUnit, id, as_of, personal)
        .await?;
    Ok(Json(list).into_response())
}

pub(crate) async fn appoint_org_unit_head(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<AppointHeadBody>,
) -> Result<Response> {
    let a = unit_manager(&s, &h).await?;
    let record = s
        .store
        .appoint_head(
            &a,
            HeadTargetKind::OrgUnit,
            id,
            b.into(),
            s.org_units.clone(),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(record)).into_response())
}

pub(crate) async fn list_workplace_heads(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(workplace_id): Path<Uuid>,
    Query(q): Query<HeadListQuery>,
) -> Result<Response> {
    let (a, personal) = record_reader(&s, &h, Target::Workplace(workplace_id)).await?;
    let as_of = parse_optional_date("as_of", q.as_of.as_deref())?;
    let list = s
        .store
        .list_head_appointments(&a, HeadTargetKind::Workplace, workplace_id, as_of, personal)
        .await?;
    Ok(Json(list).into_response())
}

pub(crate) async fn appoint_workplace_head(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(workplace_id): Path<Uuid>,
    Json(b): Json<AppointHeadBody>,
) -> Result<Response> {
    let a = manager(&s, &h, Target::Workplace(workplace_id)).await?;
    let record = s
        .store
        .appoint_head(&a, HeadTargetKind::Workplace, workplace_id, b.into(), None)
        .await?;
    Ok((StatusCode::CREATED, Json(record)).into_response())
}

pub(crate) async fn end_head(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(appointment_id): Path<Uuid>,
    Json(b): Json<EndHeadBody>,
) -> Result<Response> {
    let (reader, _) = unit_reader(&s, &h).await?;
    let (target_kind, target_id) = s
        .store
        .head_appointment_target(&reader, appointment_id)
        .await?;
    let a = match target_kind {
        HeadTargetKind::OrgUnit => unit_manager(&s, &h).await?,
        HeadTargetKind::Workplace => manager(&s, &h, Target::Workplace(target_id)).await?,
    };
    let record = s
        .store
        .end_head_appointment(&a, appointment_id, b.into(), s.org_units.clone())
        .await?;
    Ok((StatusCode::OK, Json(record)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use console_entity_domain::head_appointments::HeadRole;

    #[test]
    fn appoint_request_rejects_unknown_fields_and_parses_roles() {
        let ok: AppointHeadRequest = serde_json::from_str(
            r#"{"employee_id":"00000000-0000-0000-0000-000000000001","head_role":"ACTING","valid_from":"2026-06-01","valid_to":"2026-06-30"}"#,
        )
        .unwrap();
        assert_eq!(ok.head_role, HeadRole::Acting);
        assert_eq!(ok.valid_to.as_deref(), Some("2026-06-30"));

        let bad = serde_json::from_str::<AppointHeadRequest>(
            r#"{"employee_id":"00000000-0000-0000-0000-000000000001","head_role":"CO_HEAD","extra":true}"#,
        );
        assert!(bad.is_err());
    }

    #[test]
    fn end_request_accepts_empty_or_dated_body() {
        let empty: EndHeadRequest = serde_json::from_str("{}").unwrap();
        assert!(empty.valid_to.is_none());

        let dated: EndHeadRequest = serde_json::from_str(r#"{"valid_to":"2026-08-31"}"#).unwrap();
        assert_eq!(dated.valid_to.as_deref(), Some("2026-08-31"));
    }
}

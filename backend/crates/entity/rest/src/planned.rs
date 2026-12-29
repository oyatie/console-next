// SPDX-License-Identifier: LicenseRef-Proprietary
//! What is planned for a day of a legal entity, a business registration or a workplace, taken back before that day:
//! whoever may change the record may take back what is planned for it.

use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use console_entity_adapter_postgres::Record;
use console_entity_application::{Target, WithdrawPlanned};
use uuid::Uuid;

use crate::EntityRestState;
use crate::auth::manager;
use crate::error::RestError;

pub const LEGAL_ENTITY_PLANNED_WITHDRAW_PATH: &str =
    "/api/v1/legal-entities/{entityId}/planned-change/withdraw";
pub const REGISTRATION_PLANNED_WITHDRAW_PATH: &str =
    "/api/v1/business-registrations/{registrationId}/planned-change/withdraw";
pub const WORKPLACE_PLANNED_WITHDRAW_PATH: &str =
    "/api/v1/workplaces/{workplaceId}/planned-change/withdraw";

type Result<T> = std::result::Result<T, RestError>;

pub(crate) fn routes() -> Router<EntityRestState> {
    Router::new()
        .route(LEGAL_ENTITY_PLANNED_WITHDRAW_PATH, post(entity))
        .route(REGISTRATION_PLANNED_WITHDRAW_PATH, post(registration))
        .route(WORKPLACE_PLANNED_WITHDRAW_PATH, post(workplace))
}

async fn entity(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<WithdrawPlanned>,
) -> Result<StatusCode> {
    withdraw(&s, &h, (Target::Entity(id), Record::Entity, id), b).await
}

async fn registration(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<WithdrawPlanned>,
) -> Result<StatusCode> {
    let record = (Target::Registration(id), Record::Registration, id);
    withdraw(&s, &h, record, b).await
}

async fn workplace(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<WithdrawPlanned>,
) -> Result<StatusCode> {
    withdraw(&s, &h, (Target::Workplace(id), Record::Workplace, id), b).await
}

async fn withdraw(
    s: &EntityRestState,
    h: &HeaderMap,
    (target, record, id): (Target, Record, Uuid),
    body: WithdrawPlanned,
) -> Result<StatusCode> {
    let actor = manager(s, h, target).await?;
    s.store.withdraw_planned(&actor, record, id, body).await?;
    Ok(StatusCode::NO_CONTENT)
}

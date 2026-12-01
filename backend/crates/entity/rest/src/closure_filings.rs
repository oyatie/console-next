// SPDX-License-Identifier: LicenseRef-Proprietary
use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use console_entity_adapter_postgres::closure_filings::FilingUpdate;
use console_entity_application::Target;
use serde_json::Value;
use uuid::Uuid;

use crate::{
    EntityRestState,
    auth::{manager, manager_of},
    error::RestError,
};

pub(crate) async fn read(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, RestError> {
    let actor = manager_of(&s, &h, &[Target::Workplace(id)], false).await?;
    Ok(Json(s.store.closure_filings(&actor, id).await?))
}

pub(crate) async fn update(
    State(s): State<EntityRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    Json(body): Json<FilingUpdate>,
) -> Result<Json<Value>, RestError> {
    let actor = manager(&s, &h, Target::Workplace(id)).await?;
    Ok(Json(s.store.update_closure_filing(&actor, id, body).await?))
}

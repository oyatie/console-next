// SPDX-License-Identifier: LicenseRef-Proprietary
//! PUT /api/v1/onboarding/steps/{key}/owner: assign or clear a persisted setup step owner.

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use uuid::Uuid;

use crate::{OnboardingRestState, actor, error::RestError};

pub const STEP_SKIP_PATH: &str = "/api/v1/onboarding/steps/{step}/skip";
pub const STEP_OWNER_PATH: &str = "/api/v1/onboarding/steps/{key}/owner";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SetStepOwnerBody {
    #[serde(default)]
    owner_user_id: Option<Uuid>,
}

pub(crate) async fn put(
    State(s): State<OnboardingRestState>,
    h: HeaderMap,
    Path(key): Path<String>,
    Json(body): Json<SetStepOwnerBody>,
) -> Result<Response, RestError> {
    let a = actor(&s, &h).await?;
    let assigned = s.store.set_step_owner(&a, &key, body.owner_user_id).await?;
    Ok(Json(assigned).into_response())
}

pub(crate) async fn skip_step(
    State(s): State<OnboardingRestState>,
    h: HeaderMap,
    Path(step): Path<String>,
) -> Result<Response, RestError> {
    let a = actor(&s, &h).await?;
    s.store.skip_step(&a, &step).await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

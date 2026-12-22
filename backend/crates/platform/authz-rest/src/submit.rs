// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// The body is optional: a client that names no version submits the draft as it stands.
pub(super) async fn submit_draft(
    State(state): State<CedarPolicyRestState>,
    principal: Option<Extension<Principal>>,
    headers: HeaderMap,
    Path(draft_id): Path<Uuid>,
    body: Option<Json<SubmitDraftBody>>,
) -> Result<impl IntoResponse, RestError> {
    let principal = authorize_admin(&state, principal, &headers).await?;
    let expected = body.and_then(|Json(body)| body.expected_updated_at);
    let draft = state
        .store
        .submit_draft(principal.user_id, draft_id, expected)
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(draft))
}

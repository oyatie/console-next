// SPDX-License-Identifier: LicenseRef-Proprietary
//! The check of a draft, and its submission on what that check showed.
use crate::dto::SubmitOrgChangeRequest;
use crate::*;

pub(crate) async fn preflight(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    let detail = s
        .store
        .preflight(p.user_id, id, confined(&p))
        .await
        .map_err(RestError::store)?;
    // The run itself records nothing; whom it names does.
    if access_log::named(&detail).next().is_some() {
        access_log::detail(&s, &p, &detail).await?;
    }
    respond(&detail)
}

pub(crate) async fn submit(
    State(s): State<OrgChangeRestState>,
    h: HeaderMap,
    Path(id): Path<Uuid>,
    body: Option<Json<SubmitOrgChangeRequest>>,
) -> Result<Json<serde_json::Value>, RestError> {
    let p = principal(&s, &h).await?;
    let Json(seen) = body.unwrap_or_default();
    let check = SubmitCheck {
        receipt: seen.receipt,
        acknowledged: seen.acknowledged,
        confined: confined(&p),
    };
    respond(
        &s.store
            .submit_checked(p.user_id, id, check)
            .await
            .map_err(RestError::store)?,
    )
}

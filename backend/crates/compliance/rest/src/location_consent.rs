// SPDX-License-Identifier: LicenseRef-Proprietary
//! The signed-in person's own location consent. Consent is one row per person and
//! its branch only records the workplace it was given in, so reading or changing one's
//! own consent needs no branch unless the caller names one.
use super::*;
use console_kernel_core::ConsentId;

#[derive(Debug, Deserialize)]
pub(super) struct StatusQuery {
    branch_id: Option<BranchId>,
}

#[derive(Debug, Deserialize)]
pub(super) struct TransitionRequest {
    branch_id: Option<BranchId>,
}

#[derive(Debug, Serialize)]
pub(super) struct LocationConsentStatusResponse {
    consent_id: String,
    user_id: UserId,
    /// Absent only when there is no record and no workplace to record a first consent in.
    #[serde(skip_serializing_if = "Option::is_none")]
    branch_id: Option<BranchId>,
    state: LocationConsentState,
    may_collect: bool,
    #[serde(with = "time::serde::rfc3339::option")]
    granted_at: Option<Timestamp>,
    #[serde(with = "time::serde::rfc3339::option")]
    suspended_at: Option<Timestamp>,
    #[serde(with = "time::serde::rfc3339::option")]
    resumed_at: Option<Timestamp>,
    #[serde(with = "time::serde::rfc3339::option")]
    withdrawn_at: Option<Timestamp>,
    #[serde(with = "time::serde::rfc3339::option")]
    updated_at: Option<Timestamp>,
}

pub(super) async fn get_status(
    State(state): State<ComplianceRestState>,
    headers: HeaderMap,
    Query(query): Query<StatusQuery>,
) -> Result<Json<LocationConsentStatusResponse>, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    if let Some(requested) = query.branch_id {
        let branch_id = named_branch(&principal, requested)?;
        let consent = state
            .store
            .current_consent(principal.user_id, branch_id)
            .await
            .map_err(RestError::from_store)?;
        return Ok(Json(status_response(consent)));
    }
    let (consent, branch_id) = own_consent(&state, &principal).await?;
    Ok(Json(match (consent, branch_id) {
        (Some(consent), _) => status_response(consent),
        (None, Some(branch_id)) => {
            status_response(LocationConsent::unrecorded(principal.user_id, branch_id))
        }
        (None, None) => LocationConsentStatusResponse {
            consent_id: ConsentId::new().to_string(),
            user_id: principal.user_id,
            branch_id: None,
            state: LocationConsentState::NoRecord,
            may_collect: false,
            granted_at: None,
            suspended_at: None,
            resumed_at: None,
            withdrawn_at: None,
            updated_at: None,
        },
    }))
}

pub(super) async fn grant_consent(
    State(state): State<ComplianceRestState>,
    headers: HeaderMap,
    Json(body): Json<TransitionRequest>,
) -> Result<Json<LocationConsentStatusResponse>, RestError> {
    transition_consent(state, headers, body, ConsentTransitionKind::Grant).await
}

pub(super) async fn suspend_consent(
    State(state): State<ComplianceRestState>,
    headers: HeaderMap,
    Json(body): Json<TransitionRequest>,
) -> Result<Json<LocationConsentStatusResponse>, RestError> {
    transition_consent(state, headers, body, ConsentTransitionKind::Suspend).await
}

pub(super) async fn resume_consent(
    State(state): State<ComplianceRestState>,
    headers: HeaderMap,
    Json(body): Json<TransitionRequest>,
) -> Result<Json<LocationConsentStatusResponse>, RestError> {
    transition_consent(state, headers, body, ConsentTransitionKind::Resume).await
}

pub(super) async fn withdraw_consent(
    State(state): State<ComplianceRestState>,
    headers: HeaderMap,
    Json(body): Json<TransitionRequest>,
) -> Result<Json<LocationConsentStatusResponse>, RestError> {
    transition_consent(state, headers, body, ConsentTransitionKind::Withdraw).await
}

async fn transition_consent(
    state: ComplianceRestState,
    headers: HeaderMap,
    body: TransitionRequest,
    kind: ConsentTransitionKind,
) -> Result<Json<LocationConsentStatusResponse>, RestError> {
    let principal = principal_from_headers(&state, &headers).await?;
    let branch_id = match body.branch_id {
        Some(requested) => named_branch(&principal, requested)?,
        None => own_consent(&state, &principal).await?.1.ok_or_else(|| {
            RestError::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "location_consent_workplace_required",
                "a first location consent needs the account's workplace",
            )
        })?,
    };
    let consent = state
        .store
        .transition_consent(ConsentTransitionCommand {
            kind,
            actor: Some(principal.user_id),
            user_id: principal.user_id,
            branch_id,
            trace: current_trace_context(),
            occurred_at: time::OffsetDateTime::now_utc(),
        })
        .await
        .map_err(RestError::from_store)?;
    Ok(Json(status_response(consent)))
}

/// A branch the caller names must be in their scope and authorized there.
fn named_branch(principal: &Principal, requested: BranchId) -> Result<BranchId, RestError> {
    let branch_id = resolve_requested_branch(principal, Some(requested))?;
    authorize(principal, Action::new(Feature::Login), branch_id).map_err(RestError::from_kernel)?;
    Ok(branch_id)
}

/// The caller's own consent, and the branch it is recorded in when the request names
/// none: the record's, else the caller's only branch, else the linked employee's home
/// branch. The record is the caller's own, so the check is their capability, not a branch.
async fn own_consent(
    state: &ComplianceRestState,
    principal: &Principal,
) -> Result<(Option<LocationConsent>, Option<BranchId>), RestError> {
    console_platform_authz::authorize_capability(principal, Action::new(Feature::Login))
        .map_err(RestError::from_kernel)?;
    let consent = state
        .store
        .own_consent(principal.user_id)
        .await
        .map_err(RestError::from_store)?;
    let branch_id = match (&consent, &principal.branch_scope) {
        (Some(consent), _) => Some(consent.branch_id()),
        (None, BranchScope::Branches(branches)) if branches.len() == 1 => {
            branches.iter().copied().next()
        }
        (None, _) => state
            .store
            .linked_home_branch(principal.user_id)
            .await
            .map_err(RestError::from_store)?,
    };
    Ok((consent, branch_id))
}

fn status_response(consent: LocationConsent) -> LocationConsentStatusResponse {
    LocationConsentStatusResponse {
        consent_id: consent.id().to_string(),
        user_id: consent.user_id(),
        branch_id: Some(consent.branch_id()),
        state: consent.state(),
        may_collect: consent.state() == LocationConsentState::Granted,
        granted_at: consent.granted_at(),
        suspended_at: consent.suspended_at(),
        resumed_at: consent.resumed_at(),
        withdrawn_at: consent.withdrawn_at(),
        updated_at: consent.updated_at(),
    }
}

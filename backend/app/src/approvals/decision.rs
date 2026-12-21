// SPDX-License-Identifier: LicenseRef-Proprietary
//! The approval document's decision: an adapter over the source's own
//! command, taken only where the document read offered it, with fresh passkey
//! step-up verification enforced before opening the write transaction.
#[path = "decision_step_up.rs"]
mod step_up;

use self::step_up as step;
use self::step_up::{DecisionErr, verify_step_up};
use super::document::{OPINION_MAX, SourceKey, missing, read, source_key};
use super::*;
use axum::response::{IntoResponse, Response};
use console_orgchange_domain::StepDecisionCommand;
use console_platform_auth::StepUpAssertionRequest;
use console_settings_adapter_postgres::validate_reason_in_tx;
use console_settings_domain::code_lists::ReasonDomain;
use serde_json::json;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(super) enum Decision {
    Approve,
    Reject,
    Return,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DecisionRequest {
    pub decision: Decision,
    pub seen_fingerprint: String,
    #[serde(default)]
    pub opinion: String,
    pub reason_code: Option<String>,
    pub note: Option<String>,
    #[serde(default)]
    pub step_up: Option<StepUpAssertionRequest>,
    /// The only holder approving acknowledges the exception the approval records.
    #[serde(default)]
    pub sole_holder_acknowledged: bool,
    /// The only holder's passkey step-up, bound to the consent the document offered.
    #[serde(default)]
    pub sole_holder_step_up: Option<Value>,
}

/// What the decision will run with, settled in one snapshot with the read.
enum Admitted {
    OrgChange {
        request: Uuid,
        step: Uuid,
        command: StepDecisionCommand,
        step_up_required: bool,
    },
    PayrollRun {
        run_id: Uuid,
        decision_str: &'static str,
        reason_code: Option<String>,
        comment: Option<String>,
        expected_step_id: Option<Uuid>,
        expected_version: String,
        step_up_required: bool,
        sole_holder: bool,
    },
}

impl Admitted {
    const fn step_up_required(&self) -> bool {
        match self {
            Self::OrgChange {
                step_up_required, ..
            }
            | Self::PayrollRun {
                step_up_required, ..
            } => *step_up_required,
        }
    }
}

pub(super) fn changed() -> KernelError {
    KernelError::conflict("the approval document changed after it was read")
        .with_code("approval_document_changed")
}

/// The opinion and a rejection/return note in the step's one memo; neither is dropped.
pub(super) fn memo(opinion: &str, note: Option<&str>) -> Option<String> {
    let parts: Vec<&str> = [note.unwrap_or(""), opinion]
        .into_iter()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect();
    (!parts.is_empty()).then(|| parts.join("\n\n"))
}

pub(super) async fn post(
    State(state): State<Approvals>,
    Extension(principal): Extension<Principal>,
    Path(key): Path<String>,
    Json(body): Json<DecisionRequest>,
) -> Response {
    match decide(&state, &principal, key, body).await {
        Ok(receipt) => Json(receipt).into_response(),
        Err(refusal) => refusal.into_response(),
    }
}

pub(super) async fn decide_for_bulk(
    state: &Approvals,
    principal: &Principal,
    key: String,
    body: DecisionRequest,
) -> Result<Value, KernelError> {
    decide(state, principal, key, body)
        .await
        .map_err(DecisionErr::into_kernel)
}

async fn decide(
    state: &Approvals,
    principal: &Principal,
    key: String,
    mut body: DecisionRequest,
) -> Result<Value, DecisionErr> {
    let target = source_key(&key).ok_or_else(|| DecisionErr::Kernel(missing()))?;
    let step_up = body.step_up.take();
    let sole_holder_step_up = body.sole_holder_step_up.take();
    let reader = principal.clone();
    let returns = state.org_changes.releases().returns;
    if body.decision == Decision::Return && !returns {
        return Err(DecisionErr::Http {
            status: axum::http::StatusCode::FORBIDDEN,
            code: crate::RELEASE_GATE_CODE,
            message: "returning a document is not released on this deployment".to_owned(),
        });
    }
    // Admit first so hidden/absent/stale documents return 404/409/422 before 428.
    let admitted = console_platform_db::with_org_locking_snapshot::<_, _, crate::error::AppError>(
        &state.pool,
        principal.org_id,
        move |tx| Box::pin(async move { Ok(admit(tx, &reader, target, body, returns).await) }),
    )
    .await
    .map_err(|error| DecisionErr::Kernel(db(error)))?
    .map_err(DecisionErr::Kernel)?;

    let verified = admitted.step_up_required();
    if verified {
        verify_step_up(state, principal, step_up).await?;
    }

    match admitted {
        Admitted::OrgChange {
            request,
            step,
            mut command,
            ..
        } => {
            command.step_up_verified = verified;
            let decision_str = if command.returned {
                "RETURNED"
            } else if command.approved {
                "APPROVED"
            } else {
                "REJECTED"
            };
            let detail = console_orgchange_rest::decide_step_as(
                &state.org_changes,
                principal,
                request,
                step,
                command,
            )
            .await
            .map_err(|refusal| {
                if refusal.code() == "lifecycle.refuse.stale_version" {
                    DecisionErr::Kernel(changed())
                } else {
                    DecisionErr::OrgRefusal(refusal)
                }
            })?;
            Ok(json!({
                "decision": decision_str,
                "status": detail.summary.status.as_db(),
            }))
        }
        Admitted::PayrollRun {
            run_id,
            decision_str,
            reason_code,
            comment,
            expected_step_id,
            expected_version,
            sole_holder,
            ..
        } => {
            let sole_holder = if sole_holder {
                Some(step::sole_holder_step_up(state, sole_holder_step_up)?)
            } else {
                None
            };
            payroll_run_decide::execute_decision(
                &state.pool,
                principal,
                run_id,
                decision_str,
                reason_code,
                comment,
                expected_step_id,
                expected_version,
                (verified, sole_holder),
            )
            .await
            .map_err(DecisionErr::Kernel)
        }
    }
}

async fn admit(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    principal: &Principal,
    target: SourceKey,
    body: DecisionRequest,
    returns_released: bool,
) -> Result<Admitted, KernelError> {
    let loaded = read(tx, principal, target, returns_released)
        .await?
        .ok_or_else(missing)?;
    if body.opinion.chars().count() > OPINION_MAX {
        return Err(KernelError::validation(format!(
            "opinion: at most {OPINION_MAX} characters"
        )));
    }
    if loaded.document["fingerprint"] != json!(body.seen_fingerprint) {
        return Err(changed());
    }
    let step = loaded.step.ok_or_else(|| {
        KernelError::conflict("this document is not awaiting your decision")
            .with_code("approval_decision_unavailable")
    })?;
    if body.decision == Decision::Return && loaded.document["my_actions"]["return"].is_null() {
        return Err(
            KernelError::validation("decision: this document does not take a return")
                .with_code("approval_return_not_allowed")
                .with_field("decision"),
        );
    }
    let reason = match body.decision {
        Decision::Approve => None,
        Decision::Reject | Decision::Return => {
            let (domain, missing_msg) = if body.decision == Decision::Return {
                (
                    ReasonDomain::ApprovalReturn,
                    "reason_code: a return names its reason",
                )
            } else {
                (
                    ReasonDomain::OrgChangeReject,
                    "reason_code: a rejection names its reason",
                )
            };
            let code = body.reason_code.as_deref().ok_or_else(|| {
                KernelError::validation(missing_msg)
                    .with_code("reason_code_required")
                    .with_field("reason_code")
            })?;
            Some(
                validate_reason_in_tx(
                    tx.as_mut(),
                    principal.org_id,
                    domain,
                    code,
                    body.note.as_deref(),
                )
                .await?,
            )
        }
    };
    let combined_memo = memo(
        &body.opinion,
        reason.as_ref().and_then(|r| r.note.as_deref()),
    );
    match target {
        SourceKey::OrgChange(id) => Ok(Admitted::OrgChange {
            request: id,
            step,
            step_up_required: body.decision == Decision::Approve && loaded.step_up_required,
            command: StepDecisionCommand {
                approved: body.decision == Decision::Approve,
                returned: body.decision == Decision::Return,
                memo: combined_memo,
                expected_version: Some(loaded.version),
                reason_code: reason.map(|r| r.code),
                ..StepDecisionCommand::default()
            },
        }),
        SourceKey::PayrollRun(run_id) => {
            let decision_str = match body.decision {
                Decision::Approve => "APPROVE",
                Decision::Reject => "REJECT",
                Decision::Return => "RETURN",
            };
            let sole_holder = loaded.sole_holder.is_some();
            if sole_holder && body.decision != Decision::Approve {
                return Err(KernelError::conflict("the only holder may only approve")
                    .with_code("approval_decision_unavailable"));
            }
            if sole_holder && !body.sole_holder_acknowledged {
                return Err(KernelError::validation(
                    "sole_holder_acknowledged: approving as the only holder is acknowledged",
                )
                .with_code("acknowledge_sole_holder")
                .with_field("sole_holder_acknowledged"));
            }
            Ok(Admitted::PayrollRun {
                run_id,
                decision_str,
                reason_code: reason.map(|r| r.code),
                comment: combined_memo,
                expected_step_id: loaded.expected_step_id,
                expected_version: loaded.version,
                step_up_required: !sole_holder
                    && body.decision == Decision::Approve
                    && loaded.step_up_required,
                sole_holder,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::memo;

    #[test]
    fn the_memo_keeps_the_note_and_the_opinion() {
        assert_eq!(memo("", None), None);
        assert_eq!(memo(" reviewed ", None).as_deref(), Some("reviewed"));
        assert_eq!(
            memo("", Some("effective date")).as_deref(),
            Some("effective date")
        );
        assert_eq!(
            memo("extra context", Some("effective date")).as_deref(),
            Some("effective date\n\nextra context")
        );
    }
}

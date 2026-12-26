// SPDX-License-Identifier: LicenseRef-Proprietary
//! Bulk approval decisions: enforces tenant bulk/step-up policy per item,
//! refuses ineligible items without aborting valid items, and reuses the single
//! document decision path for each valid document.
use super::decision::decide_for_bulk;
use super::decision_request::{Decision, DecisionRequest};
use super::document::{SourceKey, read, source_key};
use super::*;
use console_orgchange_adapter_postgres::sole_holder_eligibility_in_tx;
use console_settings_adapter_postgres::resolve_in_tx;
use console_settings_domain::{SettingKey, SettingValue};
use serde_json::json;

const MAX_BULK_ITEMS: usize = 50;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct BulkDecisionRequest {
    items: Vec<BulkDecisionItem>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BulkDecisionItem {
    id: String,
    revision: i64,
    decision: Decision,
    reason_code: Option<String>,
    comment: Option<String>,
    /// What the list said a leave request costs; it is approved at no other charge.
    charge_units: Option<String>,
}

enum Precheck {
    Ready { fingerprint: String },
    Refused { code: String, message: String },
}

fn refused_json(id: &str, code: &str, message: &str) -> Value {
    json!({
        "id": id,
        "status": "REFUSED",
        "error_code": code,
        "message": message,
    })
}

pub(super) async fn post(
    State(state): State<Approvals>,
    Extension(principal): Extension<Principal>,
    Json(body): Json<BulkDecisionRequest>,
) -> Result<Json<Value>, InboxError> {
    if body.items.is_empty() || body.items.len() > MAX_BULK_ITEMS {
        return Err(KernelError::validation(format!(
            "items: supply between 1 and {MAX_BULK_ITEMS} approval documents"
        ))
        .into());
    }
    // Not with_capacity(len): the cap above bounds it, but code scanning cannot
    // see that and flags a capacity read from the request.
    let mut results = Vec::new();
    for item in body.items {
        // An item that met somebody else's work says so itself, and nothing about the request:
        // others are saved.
        let (mut outcome, busy) =
            console_platform_db::watch_busy(process_item(&state, &principal, item)).await;
        if let Some(code) = busy.filter(|_| outcome["status"] == "REFUSED") {
            outcome["error_code"] = json!(code);
        }
        results.push(outcome);
    }
    Ok(Json(json!({ "results": results })))
}

async fn process_item(state: &Approvals, principal: &Principal, item: BulkDecisionItem) -> Value {
    if let Some(id) = leave::key(&item.id) {
        return process_leave(state, principal, id, item).await;
    }
    // The route is open for either release; deciding these sources in bulk ships with returns.
    if !state.org_changes.releases().returns {
        return refused_json(
            &item.id,
            "bulk_decision_disabled",
            "bulk approval is not released",
        );
    }
    let Some(target) = source_key(&item.id) else {
        return refused_json(&item.id, "not_found", "approval document not found");
    };
    let reader = principal.clone();
    let expected_revision = item.revision;
    let item_decision = item.decision;
    let returns = state.org_changes.releases().returns;
    let precheck = console_platform_db::with_org_locking_snapshot::<_, _, crate::error::AppError>(
        &state.pool,
        principal.org_id,
        move |tx| {
            Box::pin(async move {
                Ok(precheck_item(
                    tx,
                    &reader,
                    target,
                    (expected_revision, item_decision, returns),
                )
                .await)
            })
        },
    )
    .await;

    let fingerprint = match precheck {
        Ok(Ok(Precheck::Ready { fingerprint })) => fingerprint,
        Ok(Ok(Precheck::Refused { code, message })) => {
            return refused_json(&item.id, &code, &message);
        }
        Ok(Err(err)) => {
            return refused_json(
                &item.id,
                err.code.unwrap_or("approvals.projection_unavailable"),
                &err.message,
            );
        }
        Err(err) => {
            tracing::error!(error = %err, "bulk approval precheck unavailable");
            return refused_json(
                &item.id,
                "approvals.projection_unavailable",
                "approval projection unavailable",
            );
        }
    };

    let comment = item.comment.unwrap_or_default();
    let note = (item.reason_code.as_deref() == Some("OTHER") && !comment.trim().is_empty())
        .then(|| comment.clone());
    let req = DecisionRequest {
        decision: item.decision,
        seen_fingerprint: fingerprint,
        opinion: if note.is_some() {
            String::new()
        } else {
            comment
        },
        reason_code: item.reason_code,
        note,
        step_up: None,
        // An only holder's approval binds a passkey to each document: never in bulk.
        sole_holder_acknowledged: false,
        sole_holder_step_up: None,
    };

    match decide_for_bulk(state, principal, item.id.clone(), req).await {
        Ok(mut decided) => {
            decided["document_status"] = decided["status"].take();
            decided["status"] = json!("DECIDED");
            decided["id"] = json!(item.id);
            decided
        }
        Err(err) => refused_json(
            &item.id,
            err.code.unwrap_or("approval_decision_unavailable"),
            &err.message,
        ),
    }
}

async fn process_leave(
    state: &Approvals,
    principal: &Principal,
    id: Uuid,
    item: BulkDecisionItem,
) -> Value {
    let decided = match &state.leave {
        None => Err(super::document::missing()),
        Some(_) if item.decision != Decision::Approve => {
            Err(KernelError::conflict("leave is only approved in bulk")
                .with_code("approval_decision_unavailable"))
        }
        Some(store) => {
            let shown = (item.revision, item.charge_units, item.comment);
            super::leave_decision::approve_listed(state, store, principal, id, shown).await
        }
    };
    match decided {
        Ok(receipt) => json!({
            "id": item.id,
            "status": "DECIDED",
            "decision": receipt["decision"],
            "document_status": receipt["status"],
        }),
        Err(error) => refused_json(
            &item.id,
            error
                .code
                .unwrap_or(if error.kind == console_kernel_core::ErrorKind::NotFound {
                    "not_found"
                } else {
                    "approval_decision_unavailable"
                }),
            &error.message,
        ),
    }
}

async fn precheck_item(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    principal: &Principal,
    target: SourceKey,
    (expected_revision, decision, returns_released): (i64, Decision, bool),
) -> Result<Precheck, KernelError> {
    let now: OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.as_mut())
        .await
        .map_err(db)?;

    match target {
        SourceKey::OrgChange(req_id) => {
            let resolved = resolve_in_tx(
                tx.as_mut(),
                principal.org_id,
                &[
                    SettingKey::ApprovalBulkOrgStructure,
                    SettingKey::ApprovalStepUpOrgStructure,
                ],
                None,
                now,
            )
            .await
            .map_err(db)?;
            let bulk_enabled = matches!(
                resolved.get(&SettingKey::ApprovalBulkOrgStructure),
                Some(Ok(v)) if matches!(v.value, SettingValue::Bool(true))
            );
            if !bulk_enabled {
                return Ok(Precheck::Refused {
                    code: "bulk_decision_disabled".into(),
                    message: "bulk approval is disabled by tenant policy".into(),
                });
            }
            let step_up = matches!(
                resolved.get(&SettingKey::ApprovalStepUpOrgStructure),
                Some(Ok(v)) if matches!(v.value, SettingValue::Bool(true))
            );
            let sole_holder =
                sole_holder_eligibility_in_tx(tx, principal.org_id, principal.user_id, req_id)
                    .await
                    .map_err(db)?
                    .is_some();
            if step_up || sole_holder {
                return Ok(Precheck::Refused {
                    code: "step_up_required".into(),
                    message: "step-up verification is required; decide this document individually"
                        .into(),
                });
            }
        }
        SourceKey::PayrollRun(_) => {
            let resolved = resolve_in_tx(
                tx.as_mut(),
                principal.org_id,
                &[
                    SettingKey::ApprovalBulkPayrollRun,
                    SettingKey::ApprovalStepUpPayrollRun,
                ],
                None,
                now,
            )
            .await
            .map_err(db)?;
            let bulk_enabled = matches!(
                resolved.get(&SettingKey::ApprovalBulkPayrollRun),
                Some(Ok(v)) if matches!(v.value, SettingValue::Bool(true))
            );
            if !bulk_enabled {
                return Ok(Precheck::Refused {
                    code: "bulk_decision_disabled".into(),
                    message: "bulk approval is disabled by tenant policy".into(),
                });
            }
            let step_up = matches!(
                resolved.get(&SettingKey::ApprovalStepUpPayrollRun),
                Some(Ok(v)) if matches!(v.value, SettingValue::Bool(true))
            );
            if step_up {
                return Ok(Precheck::Refused {
                    code: "step_up_required".into(),
                    message: "step-up verification is required; decide this document individually"
                        .into(),
                });
            }
        }
    }

    let Some(loaded) = read(tx, principal, target, returns_released).await? else {
        return Ok(Precheck::Refused {
            code: "not_found".into(),
            message: "approval document not found".into(),
        });
    };
    if decision == Decision::Approve && loaded.document["step_up_required"].as_bool() == Some(true)
    {
        return Ok(Precheck::Refused {
            code: "step_up_required".into(),
            message: "step-up verification is required; decide this document individually".into(),
        });
    }
    if loaded.document["revision"].as_i64() != Some(expected_revision) {
        return Ok(Precheck::Refused {
            code: "approval_document_changed".into(),
            message: "the approval document changed after it was read".into(),
        });
    }
    if loaded.step.is_none() {
        return Ok(Precheck::Refused {
            code: "approval_decision_unavailable".into(),
            message: "this document is not awaiting your decision".into(),
        });
    }
    let Some(fingerprint) = loaded.document["fingerprint"].as_str() else {
        return Ok(Precheck::Refused {
            code: "approvals.projection_unavailable".into(),
            message: "approval projection unavailable".into(),
        });
    };
    Ok(Precheck::Ready {
        fingerprint: fingerprint.to_owned(),
    })
}

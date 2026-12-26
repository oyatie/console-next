// SPDX-License-Identifier: LicenseRef-Proprietary
//! Leave asked for by the only person who can decide it: the offer to approve it on a passkey bound
//! to the document they read, and the approval with the governed exception and the finding it records.
use super::decision::changed;
use super::leave_query::LeaveRow;
use super::payroll_run_offer::{ask_to_link, review_settings};
use super::*;
use crate::wiring::orgchange_sole_holder::{
    SoleHolderKind, independent_recipients_in_tx, record_sole_holder_in_tx,
};
use console_governance_domain::exception::{RuleCode, SubjectType};
use console_identity_adapter_postgres::second_person::HolderCapability;
use console_kernel_core::BranchId;
use console_leave_adapter_postgres::decisions::own_request::{
    OthersWhoDecide, approve_as_sole_holder_in_tx, lock_approval_in_tx, others_who_decide_in_tx,
};
use console_leave_adapter_postgres::decisions::{CurrentCharge, DecideLeaveRequestCommand};
use console_leave_adapter_postgres::{PgLeaveError, ResolveLeaveChargeQuery};
use console_platform_authz::Feature;
use console_platform_db::{OpenFinding, run_best_effort_finding_tx, upsert_open_finding_tx};
use console_settings_adapter_postgres::resolve_in_tx;
use console_settings_domain::{SettingKey, SettingValue};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};

type Tx<'a> = Transaction<'a, Postgres>;

const LEAVE: SoleHolderKind = SoleHolderKind {
    rule: RuleCode::LeaveSoleHolder,
    subject_type: SubjectType::LeaveRequest,
    subject_key: "request_id",
    category: "leave_request.sole_holder",
    object_kind: "leave_request",
};

/// What is left to a viewer whose own leave nobody else can decide now.
pub(super) enum Alone {
    /// Approve it on the exception these terms record.
    Consent(Terms),
    /// No action but to ask these holders to link their accounts.
    AskToLink(Value),
}

pub(super) struct Terms {
    review_days: i64,
    ttl_days: i64,
    recipients: Vec<Uuid>,
}

/// `Some` when the viewer decides leave there, the request is their own, nobody else could decide
/// it, and the tenant lets a sole holder decide.
pub(super) async fn alone_in_tx(
    tx: &mut Tx<'_>,
    p: &Principal,
    row: &LeaveRow,
) -> Result<Option<Alone>, KernelError> {
    if row.status != "pending"
        || !row.in_scope
        || !row.bound
        || !row.own()
        || !allowed(tx, p).await?
    {
        return Ok(None);
    }
    let requester = console_kernel_core::UserId::from_uuid(row.requester_user_id);
    let routed = (row.subject_employee_id, row.branch_id);
    match others_who_decide_in_tx(tx, p.org_id, requester, routed).await? {
        OthersWhoDecide::Somebody => return Ok(None),
        OthersWhoDecide::OnlyUnlinked(holders) => {
            return Ok(Some(Alone::AskToLink(
                ask_to_link(tx, p.org_id, &holders).await?,
            )));
        }
        OthersWhoDecide::Nobody => {}
    }
    let (review_days, ttl_days) = review_settings(tx, p.org_id).await?;
    let mut recipients = independent_recipients_in_tx(
        tx,
        p.org_id,
        p.user_id,
        HolderCapability::Feature {
            feature: Feature::EmployeeDirectoryRead,
            branch: Some(BranchId::from_uuid(row.branch_id)),
        },
    )
    .await?;
    recipients.sort_unstable();
    Ok(Some(Alone::Consent(Terms {
        review_days,
        ttl_days,
        recipients,
    })))
}

async fn allowed(tx: &mut Tx<'_>, p: &Principal) -> Result<bool, KernelError> {
    let key = SettingKey::AuthzSoleHolderMode;
    let now = OffsetDateTime::now_utc();
    let settings = resolve_in_tx(tx.as_mut(), p.org_id, &[key], None, now).await?;
    Ok(
        matches!(settings.get(&key), Some(Ok(v)) if v.value == SettingValue::Code("step_up_notice_review")),
    )
}

fn hash(value: &Value) -> String {
    hex::encode(Sha256::digest(value.to_string().as_bytes()))
}

/// The consent the passkey binds: the request exactly as the document showed it, and who is told.
pub(super) fn consent(terms: &Terms, p: &Principal, row: &LeaveRow, fingerprint: &str) -> Value {
    // With nobody else to tell, the approver is sent their own copy, and the notice says so.
    let self_receipt = terms.recipients.as_slice() == [*p.user_id.as_uuid()];
    let payload = json!({
        "org_id": p.org_id, "request_id": row.id, "actor": p.user_id,
        "expected_version": row.request_version, "document": fingerprint,
        "review_days": terms.review_days, "approval_ttl_days": terms.ttl_days,
        "other_eligible_holders": 0, "notice_count": terms.recipients.len(),
        "recipients_hash": hash(&json!(terms.recipients)), "self_receipt": self_receipt,
        "notice_template": if self_receipt {
            "leave_request.sole_holder.self_receipt.v1"
        } else {
            "leave_request.sole_holder.recorded.v1"
        },
    });
    json!({ "payload_hash": hash(&payload), "payload": payload, "recipients": terms.recipients })
}

/// Records the exception and approves on it in one transaction. Whether the approver is still alone
/// is read again there, after the locks every approval takes.
pub(super) async fn approve(
    pool: &sqlx::PgPool,
    p: &Principal,
    (row, seen): (LeaveRow, String),
    (command, query, recharge): (
        DecideLeaveRequestCommand,
        ResolveLeaveChargeQuery,
        Option<CurrentCharge>,
    ),
    (passkeys, step_up): (PasskeyService, Value),
) -> Result<(), KernelError> {
    let p = p.clone();
    console_platform_db::with_audits::<_, _, PgLeaveError>(pool, p.org_id, move |tx| {
        Box::pin(async move {
            lock_approval_in_tx(tx, &query).await?;
            let Some(Alone::Consent(terms)) = alone_in_tx(tx, &p, &row).await? else {
                return Err(changed().into());
            };
            let consent = consent(&terms, &p, &row, &seen);
            let exception =
                record_sole_holder_in_tx(tx, passkeys, p.user_id, consent, step_up, LEAVE).await?;
            approve_as_sole_holder_in_tx(tx, &command, &query, recharge, exception).await?;
            find_self_approval(tx, &p, &row, exception).await;
            // The approval itself wrote its audit event.
            Ok(((), Vec::new()))
        })
    })
    .await
    .map_err(KernelError::from)
}

async fn find_self_approval(tx: &mut Tx<'_>, p: &Principal, row: &LeaveRow, exception: Uuid) {
    let (org, actor, branch) = (p.org_id, *p.user_id.as_uuid(), row.branch_id);
    let requester = row.requester_user_id;
    let entity_id = row.id.to_string();
    let subject = entity_id.clone();
    run_best_effort_finding_tx(
        tx,
        "anomaly.self_approval",
        "leave_request",
        &entity_id,
        |sp| {
            Box::pin(async move {
                if !console_platform_db::integrity_module_enabled_in_tx(sp, org).await? {
                    return Ok(());
                }
                upsert_open_finding_tx(
                    sp,
                    org,
                    OpenFinding {
                        detector_id: "anomaly.self_approval",
                        entity_type: "leave_request",
                        entity_id: &subject,
                        branch_id: Some(branch),
                        subject_user_id: Some(actor),
                        score: 1.0,
                        severity: "HIGH",
                        evidence: json!({
                            "action": "leave_request.decide",
                            "requested_by": requester,
                            "decided_by": actor,
                            "exemption_reason": "sole_holder_step_up",
                            "sole_holder_exception_id": exception,
                        }),
                    },
                )
                .await
            })
        },
    )
    .await;
}

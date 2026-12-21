// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll approval document builder, detail snapshot, and tenant policy resolution.
use super::document::{Loaded, OPINION_MAX};
use super::sources::ProjectedItem;
use super::*;
use console_kernel_core::OrgId;
use console_platform_authz::cedar_pbac::actions::approval_document_read;
use console_settings_adapter_postgres::resolve_in_tx;
use console_settings_domain::code_lists::ReasonDomain;
use console_settings_domain::{SettingKey, SettingValue};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use time::Date;

type Tx<'a> = Transaction<'a, Postgres>;

pub(super) fn map_payroll_status(
    run_status: &str,
    last_step_decision: Option<&str>,
) -> &'static str {
    match run_status {
        "SUBMITTED" => "IN_APPROVAL",
        "APPROVED" | "DISBURSEMENT_SCHEDULED" => "APPROVED",
        "PAID" | "ISSUED" => "APPLIED",
        "REJECTED" if last_step_decision == Some("RETURNED") => "RETURNED",
        "REJECTED" => "REJECTED",
        _ => "IN_APPROVAL",
    }
}

pub(super) async fn allow_return_in_tx(tx: &mut Tx<'_>, org: OrgId) -> Result<bool, KernelError> {
    let allowed: Option<bool> = sqlx::query_scalar(
        "SELECT allow_return FROM approval_policies \
         WHERE org_id = $1 AND doc_class = 'payroll_run' AND active = true \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(org.as_uuid())
    .fetch_optional(tx.as_mut())
    .await
    .map_err(db)?;
    Ok(allowed.unwrap_or(true))
}

pub(super) async fn step_up_required_in_tx(
    tx: &mut Tx<'_>,
    org: OrgId,
) -> Result<bool, KernelError> {
    let now: OffsetDateTime = sqlx::query_scalar("SELECT now()")
        .fetch_one(tx.as_mut())
        .await
        .map_err(db)?;
    let resolved = resolve_in_tx(
        tx.as_mut(),
        org,
        &[SettingKey::ApprovalStepUpPayrollRun],
        None,
        now,
    )
    .await
    .map_err(db)?;
    Ok(matches!(
        resolved.get(&SettingKey::ApprovalStepUpPayrollRun),
        Some(Ok(v)) if matches!(v.value, SettingValue::Bool(true))
    ))
}

pub(super) fn build_projected_item(
    row: &PgRow,
    box_name: &str,
    source_label_ko: &str,
    refusal: Option<&str>,
    step_up_required: bool,
    delegated_from: Option<&Value>,
) -> Result<(ProjectedItem, bool), KernelError> {
    let id: Uuid = row.try_get("id").map_err(db)?;
    let run_status: String = row.try_get("status").map_err(db)?;
    let submitted_by: Uuid = row.try_get("submitted_by").map_err(db)?;
    let period_start: Date = row.try_get("period_start").map_err(db)?;
    let period_end: Date = row.try_get("period_end").map_err(db)?;
    let pay_date: Option<Date> = row.try_get("pay_date").map_err(db)?;
    let attribution_month: Option<String> = row.try_get("attribution_month").map_err(db)?;
    let title: String = row.try_get("source_label").map_err(db)?;
    let submitter_name: String = row.try_get("submitter_name").map_err(db)?;
    let sort_at: OffsetDateTime = row.try_get("sort_at").map_err(db)?;
    let summary: String = row.try_get("summary").map_err(db)?;
    let headcount: i64 = row.try_get("headcount").map_err(db)?;
    let gross_sum: Option<i64> = row.try_get("gross_sum").map_err(db)?;
    let deductions_sum: Option<i64> = row.try_get("deductions_sum").map_err(db)?;
    let net_sum: Option<i64> = row.try_get("net_sum").map_err(db)?;
    let provisional_lines: Option<i64> = row.try_get("provisional_lines").map_err(db)?;
    let due_at: Option<OffsetDateTime> = row.try_get("due_at").map_err(db)?;
    let decided_count: i64 = row
        .try_get::<Option<i64>, _>("decided_count")
        .map_err(db)?
        .unwrap_or(0);
    let last_decision: Option<String> = row.try_get("last_decision").map_err(db)?;
    let raw_route: Option<Value> = row.try_get("route").map_err(db)?;
    let has_real_steps = raw_route.is_some();

    let route = raw_route.unwrap_or_else(|| {
        if run_status == "SUBMITTED" {
            json!([{
                "id": id,
                "role_key": "payroll_run_manage",
                "step_kind": "APPROVE",
                "assignee": "",
                "decision": "PENDING",
                "state": "current",
            }])
        } else {
            json!([])
        }
    });
    let period_prefix = period_start.to_string();
    let month_tag = attribution_month
        .as_deref()
        .unwrap_or(&period_prefix[..7.min(period_prefix.len())]);
    let doc_no = format!(
        "PAY-{month_tag}-{}",
        id.simple().to_string()[..6].to_uppercase(),
    );
    let mapped_status = map_payroll_status(&run_status, last_decision.as_deref());
    let mut facts = vec![
        json!({ "key": "pay_period", "label": "Pay period", "value": format!("{period_start} ~ {period_end}") }),
        json!({ "key": "headcount", "label": "Headcount", "value": headcount.to_string() }),
    ];
    if let Some(d) = pay_date {
        facts.push(json!({ "key": "pay_date", "label": "Pay date", "value": d.to_string() }));
    }
    if let Some(g) = gross_sum {
        facts.push(json!({ "key": "gross_total", "label": "Gross pay", "value": g.to_string() }));
    }
    if let Some(ded) = deductions_sum {
        facts.push(
            json!({ "key": "deductions_total", "label": "Deductions", "value": ded.to_string() }),
        );
    }
    if let Some(net) = net_sum {
        facts.push(json!({ "key": "net_total", "label": "Net pay", "value": net.to_string() }));
    }
    // Read from the stored calculations: confirming a rate later never clears it.
    if let Some(n) = provisional_lines.filter(|n| *n > 0) {
        facts.push(json!({ "key": "provisional_lines", "label": "Provisional lines", "value": n.to_string() }));
    }
    facts.push(json!({ "key": "payroll_status", "label": "Payroll status", "value": run_status }));

    let due_iso = due_at.map(|ts| {
        ts.format(&time::format_description::well_known::Rfc3339)
            .unwrap_or_default()
    });
    let req_iso = sort_at
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let mut document = json!({
        "id": format!("payroll_run:{id}"),
        "box": box_name,
        "title": title,
        "summary": summary,
        "document_no": doc_no,
        "decision_refusal": (box_name == "pending").then_some(refusal).flatten(),
        "source": { "key": "payroll", "label": source_label_ko },
        "status": { "key": mapped_status },
        "requester": { "id": submitted_by, "name": submitter_name },
        "requested_at": req_iso,
        "due_at": due_iso,
        "revision": decided_count + 1,
        "step_up_required": step_up_required,
        "delegated_from": (box_name == "pending").then_some(delegated_from).flatten(),
        "facts": facts,
        "route": route,
        "viewer": { "kind": "payroll_run", "id": id },
    });
    if let Some(d) = pay_date {
        document["effective_date"] = json!(d.to_string());
    }
    Ok((
        ProjectedItem {
            sort_at,
            sort_id: id,
            document,
        },
        has_real_steps,
    ))
}

#[cfg(feature = "payroll")]
async fn load_version_in_tx(
    tx: &mut Tx<'_>,
    org: OrgId,
    run_id: Uuid,
    fallback_revision: i64,
) -> Result<String, KernelError> {
    console_payroll_adapter_postgres::approval_steps::load_payroll_decision_version_in_tx(
        tx,
        *org.as_uuid(),
        run_id,
    )
    .await
    .map_err(db)
    .map(|opt| opt.unwrap_or_else(|| fallback_revision.to_string()))
}

#[cfg(feature = "payroll")]
async fn sole_holder_consent(
    tx: &mut Tx<'_>,
    p: &Principal,
    run_id: Uuid,
    version: &str,
) -> Result<Option<Value>, KernelError> {
    super::payroll_run_sole_holder::consent(tx, p, run_id, version).await
}

#[cfg(not(feature = "payroll"))]
async fn sole_holder_consent(
    _tx: &mut Tx<'_>,
    _p: &Principal,
    _run_id: Uuid,
    _version: &str,
) -> Result<Option<Value>, KernelError> {
    Ok(None)
}

/// Approval only, on a passkey bound to the consent and an acknowledgement.
fn sole_holder_offer(consent: &Value) -> Value {
    let days = consent["payload"]["review_days"].as_i64().unwrap_or(0);
    json!({
        "kind": "approve",
        "step_up_required": true,
        "sole_holder": {
            "payload_hash": consent["payload_hash"],
            "notice_count": consent["payload"]["notice_count"],
            "review_due_at": (OffsetDateTime::now_utc() + time::Duration::days(days)).date().to_string(),
        },
    })
}

#[cfg(not(feature = "payroll"))]
async fn load_version_in_tx(
    _tx: &mut Tx<'_>,
    _org: OrgId,
    _run_id: Uuid,
    fallback_revision: i64,
) -> Result<String, KernelError> {
    Ok(fallback_revision.to_string())
}

pub(super) async fn read(
    tx: &mut Tx<'_>,
    p: &Principal,
    id: Uuid,
    returns_released: bool,
) -> Result<Option<Loaded>, KernelError> {
    let org = p.org_id.to_string();
    let Some((first, has_real_steps)) = payroll_run::read_one(tx, p, id).await? else {
        let _ = approval_document_read::decide(&p.user_id.to_string(), &org, &org, false)
            .map_err(db)?;
        return Ok(None);
    };
    if !approval_document_read::decide(&p.user_id.to_string(), &org, &org, true).map_err(db)? {
        return Ok(None);
    }
    let mut document = first.document;
    let step_up_required = document["step_up_required"].as_bool().unwrap_or(false);
    let revision = document["revision"].as_i64().unwrap_or(1);
    let version = load_version_in_tx(tx, p.org_id, id, revision).await?;
    let mut facts_hash_input = document.clone();
    facts_hash_input["box"] = Value::Null;
    facts_hash_input["decision_refusal"] = Value::Null;
    facts_hash_input["delegated_from"] = Value::Null;
    let fingerprint = hex::encode(Sha256::digest(
        json!([facts_hash_input, revision, &version])
            .to_string()
            .as_bytes(),
    ));
    document["body"] = document["facts"].clone();
    document["fingerprint"] = json!(fingerprint);

    let route = document["route"].as_array().cloned().unwrap_or_default();
    let offered = document["box"] == "pending"
        && document["decision_refusal"].is_null()
        && document["status"]["key"] == "IN_APPROVAL";
    let current = route
        .iter()
        .find(|s| s["state"] == "current")
        .and_then(|s| s["id"].as_str())
        .and_then(|s| Uuid::parse_str(s).ok());
    let sole_holder = match current {
        Some(_) if !offered && document["status"]["key"] == "IN_APPROVAL" => {
            sole_holder_consent(tx, p, id, &version).await?
        }
        _ => None,
    };
    let step = current.filter(|_| offered || sole_holder.is_some());
    let undecided = route
        .iter()
        .filter(|s| s["state"] == "current" || s["state"] == "waiting")
        .count();
    document["consequence"] = json!(match step {
        Some(_) if undecided <= 1 => "final",
        Some(_) => "next_step",
        None => "",
    });
    document["opinion_max"] = json!(if step.is_some() { OPINION_MAX } else { 0 });
    let allow_ret = returns_released && allow_return_in_tx(tx, p.org_id).await?;
    document["my_actions"] = if let Some(consent) = &sole_holder {
        sole_holder_offer(consent)
    } else if step.is_some() {
        if allow_ret {
            json!({
                "kind": "approve",
                "step_up_required": step_up_required,
                "reject": { "consequence": "request_ends", "reason_domain": ReasonDomain::OrgChangeReject.as_str() },
                "return": { "consequence": "back_to_drafter", "reason_domain": ReasonDomain::ApprovalReturn.as_str() },
            })
        } else {
            json!({
                "kind": "approve",
                "step_up_required": step_up_required,
                "reject": { "consequence": "request_ends", "reason_domain": ReasonDomain::OrgChangeReject.as_str() },
            })
        }
    } else {
        json!({ "kind": "none" })
    };
    Ok(Some(Loaded {
        document,
        version,
        step,
        expected_step_id: step.filter(|_| has_real_steps),
        step_up_required,
        sole_holder,
    }))
}

#[cfg(test)]
mod tests {
    use super::map_payroll_status;

    #[test]
    fn maps_payroll_run_status_and_return_distinction() {
        assert_eq!(map_payroll_status("SUBMITTED", None), "IN_APPROVAL");
        assert_eq!(map_payroll_status("APPROVED", Some("APPROVED")), "APPROVED");
        assert_eq!(
            map_payroll_status("DISBURSEMENT_SCHEDULED", Some("APPROVED")),
            "APPROVED"
        );
        assert_eq!(map_payroll_status("PAID", Some("APPROVED")), "APPLIED");
        assert_eq!(map_payroll_status("REJECTED", Some("RETURNED")), "RETURNED");
        assert_eq!(map_payroll_status("REJECTED", Some("REJECTED")), "REJECTED");
        assert_eq!(map_payroll_status("REJECTED", None), "REJECTED");
    }
}

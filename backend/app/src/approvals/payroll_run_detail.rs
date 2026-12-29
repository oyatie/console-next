// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll approval document builder, detail snapshot, and tenant policy resolution.
use super::document::{Loaded, OPINION_MAX};
use super::payroll_run_offer::{Offer, ask_to_link, sole_holder_consent, sole_holder_offer};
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
    let revision: i64 = row.try_get("revision").map_err(db)?;
    let submission: i32 = row.try_get("submission").map_err(db)?;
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
    let people: i64 = row.try_get("overtime_people").map_err(db)?;
    if people > 0 {
        let minutes: i64 = row.try_get("overtime_minutes").map_err(db)?;
        facts.push(json!({ "key": "overtime_without_pay", "label": "Overtime with no extra pay", "value": format!("{people} people, {minutes}m") }));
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
        "pay_run": row.try_get::<Option<Value>, _>("pay_run").map_err(db)?,
        "summary": summary,
        "document_no": doc_no,
        // The requester sees it too: an unlinked submitter who is the only holder links first, then approves alone.
        "decision_refusal": matches!(box_name, "pending" | "requested").then_some(refusal).flatten(),
        "source": { "key": "payroll", "label": source_label_ko },
        "status": { "key": mapped_status },
        "requester": { "id": submitted_by, "name": submitter_name },
        "requested_at": req_iso,
        "due_at": due_iso,
        "revision": revision,
        "submission": submission,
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

#[cfg(not(feature = "payroll"))]
async fn load_version_in_tx(
    _tx: &mut Tx<'_>,
    _org: OrgId,
    _run_id: Uuid,
    fallback_revision: i64,
) -> Result<String, KernelError> {
    Ok(fallback_revision.to_string())
}

/// What an approver saw, apart from whose turn it is and what the run is called: a release beside this one, or a
/// renamed pay group, still means the same document. `Map::remove` would move the last key into the gap.
fn fingerprint(document: &Value, revision: i64, version: &str) -> String {
    let mut seen = document.clone();
    for key in ["box", "decision_refusal", "delegated_from"] {
        seen[key] = Value::Null;
    }
    if let Some(fields) = seen.as_object_mut() {
        fields.retain(|key, _| key != "pay_run");
    }
    hex::encode(Sha256::digest(
        json!([seen, revision, version]).to_string().as_bytes(),
    ))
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
    let fingerprint = fingerprint(&document, revision, &version);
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
    let offer = match current {
        Some(_) if !offered && document["status"]["key"] == "IN_APPROVAL" => {
            sole_holder_consent(tx, p, id, &version).await?
        }
        _ => None,
    };
    let (sole_holder, link_requests) = match offer {
        Some(Offer::Consent(consent)) => (Some(consent), Vec::new()),
        Some(Offer::AskToLink(holders)) => (None, holders),
        None => (None, Vec::new()),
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
    } else if !link_requests.is_empty() {
        ask_to_link(tx, p.org_id, &link_requests).await?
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
    use super::{fingerprint, map_payroll_status};
    use serde_json::json;

    /// An approver may read on a server of the previous release, which knows no `pay_run`, and decide on this one.
    #[test]
    fn the_name_of_a_run_leaves_its_fingerprint_as_the_previous_release_makes_it() {
        let before = json!({ "box": null, "title": "x", "decision_refusal": null, "delegated_from": null, "effective_date": "2026-12-31" });
        let now = json!({ "box": "pending", "title": "x", "pay_run": { "month": "2026-12" }, "decision_refusal": "r",
            "delegated_from": { "id": "d" }, "effective_date": "2026-12-31" });
        assert_eq!(fingerprint(&now, 3, "v"), fingerprint(&before, 3, "v"));
    }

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

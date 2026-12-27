// SPDX-License-Identifier: LicenseRef-Proprietary
//! One request or more for each line, asked of the served router.
use serde_json::{Value, json};
use uuid::Uuid;

use super::rows::Rows;
use crate::support;
use crate::world::World;

pub struct Door {
    pub line: &'static str,
    /// Lines the web asks for beside this one; they open none of its doors.
    pub with: &'static [&'static str],
    pub method: &'static str,
    pub uri: String,
    pub body: Option<Value>,
}

fn door(line: &'static str, method: &'static str, uri: impl Into<String>, body: Value) -> Door {
    let body = (method != "GET").then_some(body);
    let uri = uri.into();
    Door {
        line,
        with: &[],
        method,
        uri,
        body,
    }
}

pub fn doors(w: &World, r: &Rows) -> Vec<Door> {
    let a1 = &w.a1;
    let person = |tail: &str| format!("/api/v1/employees/{a1}/{tail}");
    let run = |tail: &str| format!("/api/v1/payroll/runs/{}/{tail}", r.run);
    let rename = json!([{ "op": "RENAME_ORG_UNIT", "orgUnitId": w.dept_x, "name": "Renamed" }]);
    let setting =
        json!({ "value": true, "reason_code": "POLICY_REVIEW", "scope_entity_id": w.wp_a });
    vec![
        door("org:view", "GET", "/api/v1/org-changes", json!(null)),
        door(
            "org:edit",
            "POST",
            "/api/v1/org-changes",
            json!({
            "kind": "REORG", "target": { "kind": "ORG_UNIT", "ref": w.dept_x, "label": "Unit" },
            "effectiveDate": support::today_kst(), "reason": "Review", "proposal": rename }),
        ),
        door(
            "org:approve",
            "POST",
            format!(
                "/api/v1/org-changes/{}/approval-steps/{}/decision",
                r.change, r.step
            ),
            json!({ "decision": "RETURNED", "memo": "Again" }),
        ),
        door(
            "hr_basic:view",
            "GET",
            format!("/api/v1/employees/{a1}"),
            json!(null),
        ),
        door(
            "hr_basic:edit",
            "GET",
            format!("/api/v1/hr/certificates?employee_id={a1}"),
            json!(null),
        ),
        door(
            "hr_basic:export",
            "GET",
            "/api/v1/employees/export.csv?export_purpose=INTERNAL_REVIEW",
            json!(null),
        ),
        door(
            "appointment:edit",
            "POST",
            person("lifecycle-events"),
            json!({
            "event_type": "TRANSFER", "to_org_unit_id": w.dept_y,
            "signoffs": { "privacy_notice_ack": true, "korean_labor_law_ack": true } }),
        ),
        door(
            "exit:edit",
            "POST",
            "/api/v1/hr/exit-cases",
            json!({
            "employee_id": a1, "effective_exit_date": "2027-04-30", "site_manager_note": "Leaving" }),
        ),
        door(
            "exit:approve",
            "POST",
            format!("/api/v1/hr/exit-cases/{}/confirm", r.exit),
            json!({}),
        ),
        door(
            "attendance:view",
            "GET",
            "/api/v1/attendance/exceptions",
            json!(null),
        ),
        door(
            "attendance:view",
            "GET",
            "/api/v1/settings/overtime-attestations",
            json!(null),
        ),
        door(
            "attendance:edit",
            "POST",
            "/api/v1/attendance/closes/preflight",
            json!({ "month": "2026-10", "branch_scope": w.branch_a }),
        ),
        door(
            "attendance:approve",
            "POST",
            format!("/api/v1/attendance/people/{a1}/overtime-decisions"),
            json!({
            "reason": "Late delivery", "work_date": "2026-10-02", "from_minutes": 1080, "to_minutes": 1140,
            "action": "POST_APPROVED" }),
        ),
        door(
            "leave:approve",
            "POST",
            format!("/api/v1/leave/requests/{}/decide", r.leave),
            json!({ "decision": "time_change" }),
        ),
        door("pay:view", "GET", "/api/v1/payroll/runs", json!(null)),
        door(
            "pay:edit",
            "POST",
            "/api/v1/payroll/runs",
            json!({ "pay_group_id": r.group, "kind": "REGULAR" }),
        ),
        door(
            "pay:export",
            "GET",
            run("wage-ledger?export_purpose=INTERNAL_REVIEW"),
            json!(null),
        ),
        door("bank:view", "GET", person("bank-account"), json!(null)),
        door(
            "bank:edit",
            "PUT",
            person("bank-account"),
            json!({
            "bank_code": "004", "bank_name": "KB", "account_number": "12345678901234", "holder_name": "Holder" }),
        ),
        door(
            "bank:export",
            "POST",
            person("reveal"),
            json!({ "field": "BANK_ACCOUNT", "reason_code": "IDENTITY_VERIFICATION" }),
        ),
        door(
            "evaluation:view",
            "GET",
            "/api/v1/evaluation/cycles",
            json!(null),
        ),
        door(
            "evaluation:edit",
            "POST",
            "/api/v1/evaluation/cycles",
            json!({
            "name": "2027", "kind": "REGULAR", "period_label": "2027", "due_date": "2027-12-31" }),
        ),
        Door {
            with: &["pay:view"],
            ..door(
                "sensitive:view",
                "GET",
                format!("/api/v1/payroll/pay-groups/{}", r.marked),
                json!(null),
            )
        },
        Door {
            with: &["pay:view", "pay:edit"],
            ..door(
                "sensitive:edit",
                "POST",
                "/api/v1/payroll/runs",
                json!({ "pay_group_id": r.marked, "kind": "REGULAR" }),
            )
        },
        door("access:view", "GET", "/api/v1/access/reviews", json!(null)),
        door(
            "access:edit",
            "POST",
            "/api/v1/access/roles",
            json!({ "name_ko": "Role", "lines": [] }),
        ),
        door("audit:view", "GET", "/api/audit", json!(null)),
        door(
            "audit:approve",
            "POST",
            "/api/v1/access/access-log/reviews/2026-10/start",
            json!({}),
        ),
        door("audit:export", "GET", "/api/v1/audit/export", json!(null)),
        door(
            "integrity:view",
            "GET",
            "/api/v1/integrity/findings",
            json!(null),
        ),
        door(
            "integrity:approve",
            "POST",
            format!("/api/v1/integrity/findings/{}/triage", r.finding),
            json!({ "status": "REVIEWED" }),
        ),
        door(
            "settings:view",
            "GET",
            format!("/api/v1/settings?entity={}", w.wp_a),
            json!(null),
        ),
        door(
            "settings:edit",
            "POST",
            "/api/v1/settings/payroll.cutoff_day?dry_run=true",
            setting,
        ),
        door(
            "exceptions:edit",
            "GET",
            format!("/api/v1/employees/{a1}/exceptions"),
            json!(null),
        ),
        door(
            "tenant:approve",
            "GET",
            "/api/v1/onboarding/go-live/preview",
            json!(null),
        ),
        door(
            "support_access:approve",
            "POST",
            format!("/api/v1/support-sessions/{}/decision", Uuid::new_v4()),
            json!({ "decision": "DENY" }),
        ),
    ]
}

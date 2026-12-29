// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Setup mode (owner): until go-live, permissions and policy are no blocker. A fresh tenant's
//! founder and a second admin invited and accepted during setup (a role grant that takes effect in
//! setup, no legacy role) do the setup with no step-up, refusal, routing or delay, although an
//! org-change approval route is already configured. After go-live the same acts step up, wait out
//! the notice period, ask their reason and evidence, and route, as before.

use console_kernel_core::{OrgId, UserId};
use console_platform_test_support::soft_passkey::SoftKey;
use console_settings_adapter_postgres::settings_change_binding;
use console_settings_domain::{SettingKey, SettingValue};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[path = "support/http.rs"]
mod support;
use support::{Ctx, address, ctx, employee_body, structure, tenant, today_kst};

#[path = "support/refusals.rs"]
#[allow(dead_code)]
mod refusals;
use refusals::{code, field_codes};

#[path = "platform_second_operator_api/helpers.rs"]
mod enrol;

const ADMIN: &[&str] = &["SUPER_ADMIN"];
const IDLE_TIMEOUT: &str = "/api/v1/settings/auth.idle_timeout_minutes";

/// A second admin invited during setup through the access screen's calls: an access role over org
/// (edit and approve), basic HR and appointments, granted tenant-wide to take effect in setup, and
/// the invitation accepted (one-time code, consent, passkey). The founder's invite keeps its step-up.
async fn invite_second_admin(owner: &Ctx, founder_key: &mut SoftKey, pool: &PgPool) -> Ctx {
    let (status, role) = owner
        .call(
            "POST",
            "/api/v1/access/roles",
            Some(json!({ "name_ko": "Setup admin", "lines": [
                { "domain": "org", "levels": ["edit", "approve"] },
                { "domain": "hr_basic", "levels": ["edit"] },
                { "domain": "appointment", "levels": ["edit"] },
            ]})),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{role}");
    let step_up = founder_key.step_up(pool).await;
    let (status, invited) = owner
        .call(
            "POST",
            "/api/v1/access/invites",
            Some(json!({
                "display_name": "Setup Admin", "sign_in_id": "setup_admin",
                "reason_code": "PROMOTION_OR_REASSIGNMENT",
                "grants": [{
                    "role_id": role["id"],
                    "scope": { "kind": "TENANT", "node_id": null, "include_descendants": true },
                    "effective_in_setup": true
                }],
                "step_up": step_up
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{invited}");
    let session =
        enrol::complete_otp_passkey_enrolment(&owner.service, invited["otp"].as_str().unwrap())
            .await;
    let user: Uuid = invited["user"]["id"].as_str().unwrap().parse().unwrap();
    Ctx {
        service: owner.service.clone(),
        token: session.access_token,
        org: owner.org,
        user: UserId::from_uuid(user),
        key: std::cell::Cell::new(Uuid::nil()),
    }
}

/// A rename of `dept` proposed and submitted: its status at submit.
async fn rename(admin: &Ctx, dept: &str, name: &str) -> Value {
    let (status, draft) = admin
        .call(
            "POST",
            "/api/v1/org-changes",
            Some(json!({
                "kind": "REORG", "target": { "kind": "ORG_UNIT", "ref": dept, "label": "Sales" },
                "effectiveDate": today_kst(), "reason": "team rename",
                "proposal": [{ "op": "RENAME_ORG_UNIT", "orgUnitId": dept, "name": name }],
            })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{draft}");
    let submit = format!(
        "/api/v1/org-changes/{}/submit",
        draft["id"].as_str().unwrap()
    );
    admin.call("POST", &submit, Some(json!({}))).await.1
}

/// A high-risk correction of the employee's hire date, with no step-up.
async fn correct_hire_date(admin: &Ctx, employee: &str, date: &str) -> (StatusCode, Value) {
    let (_, detail) = admin
        .call("GET", &format!("/api/v1/employees/{employee}"), None)
        .await;
    admin
        .call(
            "PATCH",
            &format!("/api/v1/employees/{employee}"),
            Some(json!({
                "expected_updated_at": detail["employee"]["updated_at"],
                "changes": { "hire_date": date }, "reason_code": "DATA_ENTRY_ERROR",
            })),
        )
        .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn founder_and_an_admin_invited_in_setup_set_up_without_hurdles_until_go_live(pool: PgPool) {
    let (org, founder) = tenant(&pool, ADMIN).await;
    let mut passkey = SoftKey::enroll(&pool, OrgId::from_uuid(org), founder).await;
    let owner = ctx(&pool, org, founder, ADMIN, None).await;
    let (entity, workplace, branch, _) = structure(&owner).await;
    // A configured approval route: it holds from go-live, never during setup.
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) \
         VALUES ($1, 'approval.policy.org_structure', '\"route\"', $2, 'BW01')",
    )
    .bind(org)
    .bind(*founder.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let admin = invite_second_admin(&owner, &mut passkey, &pool).await;

    // The founder loosens a setting: it applies at once, with no step-up and no notice period.
    let loosen = json!({ "value": 45, "reason_code": "POLICY_REVIEW" });
    let (status, loosened) = owner.call("POST", IDLE_TIMEOUT, Some(loosen)).await;
    assert_eq!(status, StatusCode::CREATED, "{loosened}");
    let in_force: bool = sqlx::query_scalar(
        "SELECT effective_from <= clock_timestamp() FROM tenant_setting_overrides WHERE id = $1::uuid",
    )
    .bind(loosened["id"].as_str().unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(in_force, "{loosened}");

    // The invited admin builds the org: a department, an org change applied at submit (no route).
    let (status, unit) = admin
        .call(
            "POST",
            "/api/v1/org-structure/units",
            Some(json!({ "kind": "DEPARTMENT", "name": "Sales", "workplace_id": workplace })),
        )
        .await;
    assert_eq!(status, StatusCode::CREATED, "{unit}");
    let dept = unit["id"].as_str().unwrap().to_owned();
    let applied = rename(&admin, &dept, "Sales One").await;
    assert_eq!(
        (&applied["status"], &applied["approvalSteps"]),
        (&json!("APPLIED"), &json!([])),
        "{applied}"
    );

    // A legal entity by grant alone, removed again with no reason asked.
    let (status, spare) = admin
        .call("POST", "/api/v1/legal-entities", Some(json!({
            "biz_kind": "CORPORATION", "name": "Spare Corp", "representation_mode": "SINGLE",
            "representatives": ["Spare Rep"], "crn": "000211-0000011", "head_office_address": address(),
            "incorporated_on": "2020-03-02",
        })))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{spare}");
    let spare = spare["record"]["id"].as_str().unwrap().to_owned();
    let (status, voided) = admin
        .call(
            "POST",
            &format!("/api/v1/legal-entities/{spare}/void"),
            Some(json!({})),
        )
        .await;
    assert!(status.is_success(), "{status} {voided}");

    // The business registration number corrected with nothing but the number.
    let registration: Uuid = sqlx::query_scalar(
        "SELECT id FROM business_registrations WHERE legal_entity_id = $1::uuid",
    )
    .bind(&entity)
    .fetch_one(&pool)
    .await
    .unwrap();
    let corrections =
        format!("/api/v1/business-registrations/{registration}/identifier-corrections");
    let (status, fixed) = admin
        .call(
            "POST",
            &corrections,
            Some(json!({ "field": "brn", "value": "000-81-00071" })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{fixed}");
    assert_eq!(fixed["change_mode"], "SETUP", "{fixed}");

    // A second workplace renamed as entered (no date, no reason asked), then deleted with no reason.
    let (status, annex) = admin
        .call("POST", &format!("/api/v1/legal-entities/{entity}/workplaces"), Some(json!({
            "name": "Annex", "registration_id": registration, "same_address_as_registration": true,
            "opened_on": "2020-03-02", "insurance": { "shortcut": "ALL_ESTABLISHED_NUMBERS_LATER" },
        })))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{annex}");
    let current = &annex["record"]["current"];
    let annex = annex["record"]["id"].as_str().unwrap().to_owned();
    let (status, renamed) = admin
        .call("PUT", &format!("/api/v1/workplaces/{annex}"), Some(json!({
            "expected_version": current["version"], "effective_from": current["effective_from"],
            "reason_code": "ENTRY_CORRECTION", "name": "Annex Two", "registration_id": registration,
            "same_address_as_registration": true, "opened_on": "2020-03-02", "status": "CONTINUING",
        })))
        .await;
    assert_eq!(status, StatusCode::OK, "{renamed}");
    assert_eq!(
        (
            &renamed["record"]["current"]["name"],
            &renamed["record"]["current"]["effective_from"]
        ),
        (&json!("Annex Two"), &current["effective_from"]),
        "{renamed}"
    );
    let (status, voided) = admin
        .call(
            "POST",
            &format!("/api/v1/workplaces/{annex}/void"),
            Some(json!({})),
        )
        .await;
    assert!(status.is_success(), "{status} {voided}");

    // People: hired, placed, and a high-risk field corrected with no step-up and no review.
    let mut hire = employee_body("S-001", &branch, &dept);
    hire["hire_date"] = json!("2026-01-02");
    let (status, created) = admin.call("POST", "/api/v1/employees", Some(hire)).await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let employee = created["employee"]["id"].as_str().unwrap().to_owned();
    let (status, bound) = admin
        .call("POST", "/api/v1/employment-assignments", Some(json!({
            "employee_id": employee, "legal_entity_id": entity, "workplace_id": workplace, "valid_from": "2026-01-02",
        })))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{bound}");
    let (status, corrected) = correct_hire_date(&admin, &employee, "2025-12-01").await;
    assert_eq!(status, StatusCode::OK, "{corrected}");
    assert_eq!(
        (&corrected["applied"], &corrected["review_required"]),
        (&json!(["hire_date"]), &json!(false)),
        "{corrected}"
    );
    let requests: i64 =
        sqlx::query_scalar("SELECT count(*) FROM change_requests WHERE org_id = $1")
            .bind(org)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(requests, 0);

    // Someone hired with no legal entity is listed at go-live, never held; one call places them from their hire date.
    let mut unplaced = employee_body("S-002", &branch, &dept);
    unplaced["hire_date"] = json!("2026-02-01");
    // No department: nothing places them on the way in.
    unplaced.as_object_mut().unwrap().remove("org_unit_id");
    let (status, created) = admin
        .call("POST", "/api/v1/employees", Some(unplaced))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{created}");
    let (status, preview) = owner
        .call("GET", "/api/v1/onboarding/go-live/preview", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let line = preview["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["code"] == "entity_unknown_people")
        .unwrap_or_else(|| panic!("{preview}"));
    assert_eq!(line["count"], 1, "{preview}");
    assert_eq!(preview["blockers"], json!([]), "{preview}");
    let (status, placed) = admin
        .call(
            "POST",
            "/api/v1/employment-assignments/assign-entity",
            Some(json!({ "legal_entity_id": entity })),
        )
        .await;
    assert_eq!((status, &placed), (StatusCode::OK, &json!({ "placed": 1 })));

    // Go-live keeps its passkey step-up.
    let (status, preview) = owner
        .call("GET", "/api/v1/onboarding/go-live/preview", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    assert_eq!(preview["blockers"], json!([]), "{preview}");
    let step_up = passkey.step_up(&pool).await;
    let (status, done) = owner
        .call(
            "POST",
            "/api/v1/onboarding/go-live",
            Some(json!({ "digest": preview["digest"], "step_up": step_up })),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{done}");

    // After go-live the same acts behave as before: routed, stepped up, reason and evidence asked.
    // The number of a signing, which is all a page of the release before sends, stands for none.
    let mut loosen = json!({ "value": 60, "reason_code": "POLICY_REVIEW", "step_up_assertion_id": Uuid::new_v4() });
    let (status, refused) = owner.call("POST", IDLE_TIMEOUT, Some(loosen.clone())).await;
    assert_eq!(
        (status, code(&refused)),
        (StatusCode::FORBIDDEN, "step_up_required"),
        "{refused}"
    );
    // Signed with the passkey it is kept, and starts a day later although no date was given.
    let binding = settings_change_binding(
        None,
        SettingKey::AuthIdleTimeoutMinutes,
        &SettingValue::Int(60),
    );
    loosen["step_up"] = passkey.bound_step_up(&pool, owner.user, binding).await;
    let (status, changed) = owner.call("POST", IDLE_TIMEOUT, Some(loosen)).await;
    assert_eq!(status, StatusCode::CREATED, "{changed}");
    let waits: bool = sqlx::query_scalar(
        "SELECT $1::timestamptz BETWEEN now() + interval '23 hours' AND now() + interval '25 hours'",
    )
    .bind(changed["effective_from"].as_str().unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(waits, "{changed}");
    let routed = rename(&admin, &dept, "Sales Two").await;
    assert_ne!(routed["status"], "APPLIED", "{routed}");
    let (_, refused) = correct_hire_date(&admin, &employee, "2025-11-03").await;
    assert_eq!(code(&refused), "step_up_required", "{refused}");
    let (status, refused) = admin
        .call(
            "POST",
            &corrections,
            Some(json!({ "field": "brn", "value": "000-81-00009" })),
        )
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    let fields = field_codes(&refused);
    for field in ["document_id", "reason_code"] {
        assert!(
            fields.contains(&(field.to_owned(), "required".to_owned())),
            "{refused}"
        );
    }
}

/// 인사 is open from the start: with no legal entity, workplace or department a person is
/// registered from a name and a hire date and lands unplaced, in setup and again after go-live;
/// placement is asked for where it is needed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_is_registered_unplaced_with_no_structure_before_and_after_go_live(pool: PgPool) {
    let (org, ops) = tenant(&pool, &["SUPER_ADMIN"]).await;
    let owner = ctx(&pool, org, ops, &["SUPER_ADMIN"], None).await;
    let (status, modules) = owner.call("GET", "/api/v1/onboarding/modules", None).await;
    assert_eq!(status, StatusCode::OK, "{modules}");
    let people = modules
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["key"] == "people")
        .unwrap_or_else(|| panic!("{modules}"));
    assert_eq!(
        (&people["ready"], &people["unblock"]),
        (&json!(true), &Value::Null)
    );
    for (number, operating) in [("U-001", false), ("U-002", true)] {
        if operating {
            // rls-arming: ok owner moves the fixture tenant to operations; the hire runs as console_rt.
            sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING' WHERE org_id = $1")
                .bind(org)
                .execute(&pool)
                .await
                .unwrap();
        }
        let body = json!({
            "employee_number": number, "name": format!("미배치{number}"),
            "hire_date": today_kst(), "idempotency_key": format!("unplaced-{number}"),
        });
        let (status, created) = owner.call("POST", "/api/v1/employees", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let employee = Uuid::parse_str(created["employee"]["id"].as_str().unwrap()).unwrap();
        // rls-arming: ok owner reads back that nothing placed the person.
        let placed: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM employment_assignments WHERE employee_id = $1 AND superseded_at IS NULL",
        )
        .bind(employee)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(placed, 0, "{created}");
    }
}

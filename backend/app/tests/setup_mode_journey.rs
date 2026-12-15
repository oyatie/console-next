#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Setup mode (owner): until go-live, permissions and policy are no blocker. A fresh tenant's
//! founder and a second admin invited during setup (a role grant that takes effect in setup, no
//! legacy role) do the setup with no step-up, refusal, routing or delay, although an org-change
//! approval route is already configured. After go-live the same acts step up, ask their reason and
//! evidence, and route, as before.

use console_kernel_core::{OrgId, UserId};
use console_platform_test_support::soft_passkey::SoftKey;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[path = "support/http.rs"]
mod support;
use support::{Ctx, add_user, address, ctx, employee_body, structure, tenant, today_kst};

#[path = "support/refusals.rs"]
mod refusals;
use refusals::{code, field_codes};

const ADMIN: &[&str] = &["SUPER_ADMIN"];

/// An access role over org (edit and approve), basic HR and appointments, granted tenant-wide to
/// take effect in setup: what an invitation accepted during setup leaves behind.
async fn second_admin(pool: &PgPool, org: Uuid, founder: Uuid) -> UserId {
    let admin = add_user(pool, org, &[]).await;
    let role = Uuid::new_v4();
    sqlx::query(
        "WITH r AS (INSERT INTO access_roles (org_id, id, name_ko, status, version, created_by) \
           VALUES ($1, $2, 'Setup admin', 'ACTIVE', 1, $3) RETURNING org_id, id), \
         v AS (INSERT INTO access_role_versions (org_id, role_id, version, name_ko, status, change_mode, created_by) \
           SELECT org_id, id, 1, 'Setup admin', 'ACTIVE', 'SETUP', $3 FROM r RETURNING org_id, role_id) \
         INSERT INTO access_role_lines (org_id, role_id, version, domain, levels) \
           SELECT v.org_id, v.role_id, 1, l.domain, l.levels FROM v, (VALUES \
             ('org', ARRAY['edit', 'approve']), ('hr_basic', ARRAY['edit']), ('appointment', ARRAY['edit'])) AS l (domain, levels)",
    )
    .bind(org)
    .bind(role)
    .bind(founder)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, valid_from, effective_in_setup, \
           change_mode, reason_code, granted_by) \
         VALUES ($1, $2, $3, 'TENANT', now() - interval '1 minute', true, 'SETUP', 'INVITE', $4)",
    )
    .bind(org)
    .bind(*admin.as_uuid())
    .bind(role)
    .bind(founder)
    .execute(pool)
    .await
    .unwrap();
    admin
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
    admin.call("POST", &submit, None).await.1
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
    let second = second_admin(&pool, org, *founder.as_uuid()).await;
    let admin = ctx(&pool, org, second, &[], None).await;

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

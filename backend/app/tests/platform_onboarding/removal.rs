// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_platform_test_support::soft_passkey::SoftKey;
use uuid::Uuid;

#[path = "trial.rs"]
mod trial;
use trial::{Trial, rows, send};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_that_recorded_nothing_is_removed_after_its_admin_tried_the_product(
    owner: PgPool,
) {
    let trial = Trial::open(&owner).await;
    let request = Uuid::new_v4();
    let support = |id: Uuid, revision: i32, action: &str| {
        json!({"id": id, "request_id": request, "category": "SUPPORT", "expected_revision": revision,
               "action": action, "message": "How do I start?"})
    };
    trial
        .act(
            "POST",
            "/api/v1/tenant/platform-requests",
            support(request, 0, "OPEN"),
        )
        .await;
    let queue = format!("/api/platform/requests?org_id={}", trial.org);
    for (revision, action) in [(1, "REPLY"), (2, "RESOLVE")] {
        trial.is_kept(&owner, "an unfinished request").await;
        let next = support(Uuid::new_v4(), revision, action);
        let (status, body) = send(&trial.service, &trial.vendor, "POST", &queue, next).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    let domain = "/api/v1/tenant/company-domain/request";
    trial
        .act("POST", domain, json!({"slug": "trial-two"}))
        .await;
    trial.is_kept(&owner, "a domain request").await;
    trial.act("DELETE", domain, Value::Null).await;
    let admin = trial.admin;
    let role = json!({"role_key": "trial_role", "display_name": "Trial",
        "permissions": [{"feature_key": "employee_directory_read", "permission_level": "allow"}]});
    for (method, uri, body) in [
        (
            "PUT",
            "/api/v1/me/notification-policies",
            json!({"scope": "category", "category": "platform.request.update"}),
        ),
        (
            "PUT",
            "/api/v1/onboarding/steps/entity/owner",
            json!({"owner_user_id": admin.to_string()}),
        ),
        (
            "POST",
            "/api/v1/settings/auth.idle_timeout_minutes",
            json!({"value": 45, "expected_version": "code_default"}),
        ),
        (
            "POST",
            "/api/v1/reason-codes",
            json!({"domain": "approval_return", "label_ko": "Trial", "requires_note": false}),
        ),
        (
            "POST",
            "/api/v1/roster-fields",
            json!({"label": "Trial", "value_type": "TEXT", "section": "JOB"}),
        ),
        (
            "PUT",
            "/api/v1/employee-number-rules",
            json!({"scope_kind": "TENANT", "prefix": "A", "width": 4}),
        ),
        (
            "POST",
            "/api/v1/access/roles",
            json!({"name_ko": "Trial", "status": "ACTIVE", "lines": [{"domain": "org", "levels": ["view"]}]}),
        ),
        (
            "POST",
            "/api/v1/access/requests",
            json!({"screen": "people", "reason_code": "NEW_DUTY"}),
        ),
        ("POST", "/api/v1/access/reviews/2026-Q4/start", Value::Null),
        ("POST", "/api/v1/policy/roles", role),
        (
            "POST",
            "/api/v1/policy/drafts",
            json!({"draft_key": "trial.rule", "title": "Trial", "blocks": {
            "effect": "forbid", "action": "employee_directory_read", "resource_type": "employee", "conditions": []}}),
        ),
        ("PUT", "/api/v1/me/workspace", json!({"layout": {}})),
        (
            "PUT",
            "/api/v1/console/rollout/opt-in",
            json!({"opt_in": true}),
        ),
        (
            "PUT",
            "/api/v1/console/rollout/org-flag",
            json!({"enabled": true}),
        ),
    ] {
        trial.act(method, uri, body).await;
    }
    for own in [
        "INSERT INTO employee_views (org_id, user_id, id, name, filters) VALUES ($1, $2, gen_random_uuid(), 'Trial', '{}')",
        "INSERT INTO messenger_presence (org_id, user_id, last_activity_at, updated_at) VALUES ($1, $2, now(), now())",
    ] {
        let saved = sqlx::query(own).bind(trial.org).bind(*admin.as_uuid());
        saved.execute(&owner).await.unwrap();
    }
    assert_eq!(trial.listed().await, json!([true, null]));
    let (status, body) = trial.remove().await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    let left: i64 = sqlx::query_scalar("SELECT count(*) FROM organizations WHERE id = $1")
        .bind(trial.org)
        .fetch_one(&owner)
        .await
        .unwrap();
    assert_eq!(left, 0);
}

/// One record deletes with the organization and the other restricts it; both must stop a removal.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_with_an_event_or_a_task_keeps_everything(owner: PgPool) {
    let trial = Trial::open(&owner).await;
    let event = json!({"scope_type": "TENANT", "title": "Kickoff",
        "starts_at": "2027-01-04T00:00:00Z", "ends_at": "2027-01-04T01:00:00Z"});
    let task = trial
        .act("POST", "/api/v1/me/todos", json!({"text": "Call"}))
        .await;
    let (status, body) = trial.remove().await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::CONFLICT, &json!("tenant_has_data")),
        "{body}"
    );
    trial
        .act(
            "DELETE",
            &format!("/api/v1/me/todos/{}", task["id"].as_str().unwrap()),
            Value::Null,
        )
        .await;
    trial
        .act("POST", "/api/v1/collaboration/calendar/events", event)
        .await;
    let (status, body) = trial.remove().await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (StatusCode::CONFLICT, &json!("tenant_has_data")),
        "{body}"
    );
    let kept: i64 =
        sqlx::query_scalar("SELECT count(*) FROM collaboration_calendar_events WHERE org_id = $1")
            .bind(trial.org)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(kept, 1);
    trial.act("GET", "/api/v1/users", Value::Null).await;
}

/// Going live needs no legal entity and no employee, so neither may be what protects a live customer.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_live_tenant_without_an_entity_or_employee_is_kept(owner: PgPool) {
    let trial = Trial::open(&owner).await;
    let mut key = SoftKey::enroll(&owner, OrgId::from_uuid(trial.org), trial.admin).await;
    trial.accept_terms().await;
    let preview = trial
        .act("GET", "/api/v1/onboarding/go-live/preview", Value::Null)
        .await;
    assert_eq!(preview["blockers"], json!([]), "{preview}");
    let start = json!({"digest": preview["digest"], "step_up": key.step_up(&owner).await,
        "sole_holder_acknowledged": true});
    trial.act("POST", "/api/v1/onboarding/go-live", start).await;
    trial.is_kept(&owner, "live").await;
    // A customer that went live before terms were recorded.
    sqlx::query("DELETE FROM tenant_terms_acceptances WHERE org_id = $1")
        .bind(trial.org)
        .execute(&owner)
        .await
        .unwrap();
    trial.is_kept(&owner, "live without recorded terms").await;
}

/// A tenant already in use when the go-live step was introduced has no go-live record.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_operating_tenant_without_a_go_live_record_is_kept(owner: PgPool) {
    let trial = Trial::open(&owner).await;
    sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING' WHERE org_id = $1")
        .bind(trial.org)
        .execute(&owner)
        .await
        .unwrap();
    trial.is_kept(&owner, "operating").await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_that_accepted_the_terms_is_kept(owner: PgPool) {
    let trial = Trial::open(&owner).await;
    trial.accept_terms().await;
    trial.is_kept(&owner, "accepted terms").await;
}

/// The first admin's account goes with an empty tenant; a colleague's never does.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_with_a_second_administrator_is_kept(owner: PgPool) {
    let trial = Trial::open(&owner).await;
    let org = OrgId::from_uuid(trial.org);
    let mut key = SoftKey::enroll(&owner, org, trial.admin).await;
    let invite = json!({"display_name": "Second", "sign_in_id": "second", "grants": [],
        "step_up": key.step_up(&owner).await});
    let invited = trial.act("POST", "/api/v1/access/invites", invite).await;
    trial.is_kept(&owner, "an invited colleague").await;
    let second: Uuid = invited["user"]["id"].as_str().unwrap().parse().unwrap();
    console_platform_test_support::seed_passkey(&owner, org, UserId::from_uuid(second)).await;
    let holder = json!({"account_id": second, "step_up": key.step_up(&owner).await});
    trial
        .act("POST", "/api/v1/access/ops/holders", holder)
        .await;
    trial.is_kept(&owner, "a second administrator").await;
}

/// A broken account is a fault to investigate, never a reason to tell the vendor the tenant has data.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_removal_stopped_by_an_account_guard_is_a_server_error(owner: PgPool) {
    let trial = Trial::open(&owner).await;
    sqlx::query("DELETE FROM auth_security.account_id_reservations WHERE account_id = $1")
        .bind(trial.admin.as_uuid())
        .execute(&owner)
        .await
        .unwrap();
    let before = rows(&owner, trial.org).await;
    let (status, body) = trial.remove().await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
    assert_eq!(rows(&owner, trial.org).await, before);
}

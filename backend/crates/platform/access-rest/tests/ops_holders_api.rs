// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Live Postgres HTTP verification for at-most-two ops account holder invariants
//! and self-only holder release under `console_rt` (`FORCE RLS`).

mod support;

use axum::http::{Method, StatusCode};
use console_kernel_core::{OrgId, UserId};
use console_platform_test_support::soft_passkey::SoftKey;
use serde_json::json;
use sqlx::PgPool;
use support::{grant_op, world};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn ops_holders_enforce_two_holder_cap_zero_grants_and_self_only_release(pool: PgPool) {
    let mut w = world(pool).await;

    let (st, initial) = w.call(Method::GET, "/api/v1/access/ops", w.ops, None).await;
    assert_eq!(st, StatusCode::OK, "{initial}");
    assert_eq!(initial["max_holders"], 2);
    assert_eq!(initial["holders"].as_array().unwrap().len(), 1);
    // Whom the only holder can name: a passkey and no roles, as the command asks.
    let named = |read: &serde_json::Value| -> Vec<String> {
        read["candidates"]
            .as_array()
            .unwrap()
            .iter()
            .map(|one| one["account_id"].as_str().unwrap().to_owned())
            .collect()
    };
    let hr = w.hr.as_uuid().to_string();
    assert!(named(&initial).contains(&hr));
    assert!(!named(&initial).contains(&w.hr2.as_uuid().to_string()));

    let hr_step = w.hr_key.step_up(&w.owner).await;
    let (st, denied) = w
        .call(
            Method::POST,
            "/api/v1/access/ops/holders",
            w.hr,
            Some(json!({ "account_id": w.hr2.as_uuid(), "step_up": hr_step })),
        )
        .await;
    assert_eq!(st, StatusCode::FORBIDDEN, "{denied}");

    let step = w.ops_key.step_up(&w.owner).await;
    let (st, no_pk) = w
        .call(
            Method::POST,
            "/api/v1/access/ops/holders",
            w.ops,
            Some(json!({ "account_id": w.hr2.as_uuid(), "step_up": step })),
        )
        .await;
    assert_eq!(
        (st, no_pk["error"]["code"].clone()),
        (StatusCode::CONFLICT, json!("ops_candidate_needs_passkey"))
    );

    let role = w
        .role(
            "HR Viewer",
            json!([{ "domain": "hr_basic", "levels": ["view"] }]),
        )
        .await;
    let granted = w
        .grant(json!([grant_op(w.hr, role, "TENANT", None, true)]))
        .await;
    let grant_id = granted[0]["id"].as_str().unwrap();
    let (_, read) = w.call(Method::GET, "/api/v1/access/ops", w.ops, None).await;
    assert!(!named(&read).contains(&hr), "roles come off first");
    let step = w.ops_key.step_up(&w.owner).await;
    let (st, has_grants) = w
        .call(
            Method::POST,
            "/api/v1/access/ops/holders",
            w.ops,
            Some(json!({ "account_id": w.hr.as_uuid(), "step_up": step })),
        )
        .await;
    assert_eq!(
        (st, has_grants["error"]["code"].clone()),
        (StatusCode::CONFLICT, json!("ops_candidate_has_grants"))
    );

    w.grant(json!([{ "op": "revoke", "grant_id": grant_id }]))
        .await;
    let step = w.ops_key.step_up(&w.owner).await;
    let (st, two_holders) = w
        .call(
            Method::POST,
            "/api/v1/access/ops/holders",
            w.ops,
            Some(json!({ "account_id": w.hr.as_uuid(), "step_up": step })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{two_holders}");
    assert_eq!(two_holders["holders"].as_array().unwrap().len(), 2);

    let _hr2_key = SoftKey::enroll(&w.owner, OrgId::from_uuid(w.org), w.hr2).await;
    let step = w.ops_key.step_up(&w.owner).await;
    let (st, cap) = w
        .call(
            Method::POST,
            "/api/v1/access/ops/holders",
            w.ops,
            Some(json!({ "account_id": w.hr2.as_uuid(), "step_up": step })),
        )
        .await;
    assert_eq!(
        (st, cap["error"]["code"].clone()),
        (StatusCode::CONFLICT, json!("ops_holder_limit_reached"))
    );

    let step = w.ops_key.step_up(&w.owner).await;
    let (st, self_only) = w
        .call(
            Method::POST,
            "/api/v1/access/ops/holders/release",
            w.ops,
            Some(json!({ "target_account_id": w.hr.as_uuid(), "step_up": step })),
        )
        .await;
    assert_eq!(
        (st, self_only["error"]["code"].clone()),
        (StatusCode::FORBIDDEN, json!("ops_release_self_only"))
    );

    // Once `hr` is designated, `w.token(w.hr)` in `World` needs `is_tenant_ops` via DB or fresh principal:
    // Note: `AccessRest` auth middleware loads `is_tenant_ops` from DB for tenant sessions!
    let hr_step = w.hr_key.step_up(&w.owner).await;
    let (st, after_release) = w
        .call(
            Method::POST,
            "/api/v1/access/ops/holders/release",
            w.hr,
            Some(json!({ "reason": "handover complete", "step_up": hr_step })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{after_release}");
    assert_eq!(after_release["holders"].as_array().unwrap().len(), 1);

    let step = w.ops_key.step_up(&w.owner).await;
    let (st, last_holder) = w
        .call(
            Method::POST,
            "/api/v1/access/ops/holders/release",
            w.ops,
            Some(json!({ "reason": "cannot leave zero", "step_up": step })),
        )
        .await;
    assert_eq!(
        (st, last_holder["error"]["code"].clone()),
        (StatusCode::CONFLICT, json!("last_ops_holder"))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_designated_ops_holder_holds_the_founding_admin_role(pool: PgPool) {
    let mut w = world(pool).await;
    let step = w.ops_key.step_up(&w.owner).await;
    let (st, body) = w
        .call(
            Method::POST,
            "/api/v1/access/ops/holders",
            w.ops,
            Some(json!({ "account_id": w.hr.as_uuid(), "step_up": step })),
        )
        .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    // The second ops holder can do what the founding admin does: the screens and the role-keyed
    // reads that gate on SUPER_ADMIN admit them too.
    let roles: Vec<String> = sqlx::query_scalar("SELECT roles FROM users WHERE id = $1")
        .bind(w.hr.as_uuid())
        .fetch_one(&w.owner)
        .await
        .unwrap();
    assert_eq!(roles, ["SUPER_ADMIN"]);
}

async fn roles(owner: &PgPool, account: UserId) -> Vec<String> {
    sqlx::query_scalar("SELECT roles FROM users WHERE id = $1")
        .bind(account.as_uuid())
        .fetch_one(owner)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn release_takes_back_only_the_role_its_designation_added(pool: PgPool) {
    // regression: release kept the SUPER_ADMIN a designation added, so designating and then
    // releasing left a standing admin outside the grants and the two-holder cap.
    let mut w = world(pool).await;
    sqlx::query("UPDATE users SET roles = '{SUPER_ADMIN}' WHERE id = $1")
        .bind(w.hr2.as_uuid())
        .execute(&w.owner)
        .await
        .unwrap();
    let mut hr2_key = SoftKey::enroll(&w.owner, OrgId::from_uuid(w.org), w.hr2).await;
    let held_before = [
        (w.hr, json!("SUPER_ADMIN"), Vec::<String>::new()),
        (w.hr2, json!(null), vec!["SUPER_ADMIN".to_owned()]),
    ];
    for (account, added, after_release) in held_before {
        let step = w.ops_key.step_up(&w.owner).await;
        let body = json!({ "account_id": account.as_uuid(), "step_up": step });
        let (st, out) = w
            .call(
                Method::POST,
                "/api/v1/access/ops/holders",
                w.ops,
                Some(body),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{out}");
        assert_eq!(roles(&w.owner, account).await, ["SUPER_ADMIN"]);
        let designated: serde_json::Value = sqlx::query_scalar(
            "SELECT after_snap FROM audit_events \
             WHERE action = 'ops_holder.designate' AND after_snap->>'designated_user_id' = $1",
        )
        .bind(account.as_uuid().to_string())
        .fetch_one(&w.owner)
        .await
        .unwrap();
        assert_eq!(designated["added_role"], added, "{designated}");
        let step = if account == w.hr2 {
            hr2_key.step_up(&w.owner).await
        } else {
            w.hr_key.step_up(&w.owner).await
        };
        let (st, out) = w
            .call(
                Method::POST,
                "/api/v1/access/ops/holders/release",
                account,
                Some(json!({ "step_up": step })),
            )
            .await;
        assert_eq!(st, StatusCode::OK, "{out}");
        assert_eq!(roles(&w.owner, account).await, after_release);
    }
}

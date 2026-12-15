// SPDX-License-Identifier: LicenseRef-Proprietary
//! Owner rule: during SETUP an invite's grants ask no reason; they record SETUP_ENTRY.
//! After go-live the same invite without a reason is refused as before.
use super::*;

async fn invite(w: &mut World, role: Uuid, login: &str, idem: &str) -> (StatusCode, Value) {
    let body = json!({
        "display_name": "Setup Invitee",
        "sign_in_id": login,
        "grants": [{
            "role_id": role,
            "scope": { "kind": "WORKPLACE", "node_id": w.wp_a, "include_descendants": true },
            "effective_in_setup": true
        }],
        "step_up": w.ops_key.step_up(&w.owner).await
    });
    call_idem(
        w,
        Method::POST,
        "/api/v1/access/invites",
        w.ops,
        Some(idem),
        Some(body),
    )
    .await
}

async fn grant_reasons(w: &World, login: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT g.reason_code FROM access_grants g \
         JOIN user_sign_in_ids s ON s.user_id = g.account_id AND s.org_id = g.org_id \
         WHERE g.org_id = $1 AND s.login = $2",
    )
    .bind(w.org)
    .bind(login)
    .fetch_all(&w.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_invite_without_a_reason_records_the_setup_reason(pool: PgPool) {
    let mut w = world(pool).await;
    let role = w
        .role(
            "Setup HR",
            json!([{ "domain": "hr_basic", "levels": ["edit"] }]),
        )
        .await;
    let (st, created) = invite(&mut w, role, "setup_invitee", "idem-setup-reason-0001").await;
    assert_eq!(st, StatusCode::CREATED, "{created}");
    assert_eq!(grant_reasons(&w, "setup_invitee").await, ["SETUP_ENTRY"]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_an_invite_without_a_reason_is_refused(pool: PgPool) {
    let mut w = world(pool).await;
    let role = w
        .role(
            "Live HR",
            json!([{ "domain": "hr_basic", "levels": ["edit"] }]),
        )
        .await;
    w.go_live().await;
    let (st, refused) = invite(&mut w, role, "live_invitee", "idem-setup-reason-0002").await;
    assert_eq!(
        (st, refused["error"]["code"].clone()),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!("reason_code_invalid")
        ),
        "{refused}"
    );
    let users: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM user_sign_in_ids WHERE org_id = $1 AND login = 'live_invitee'",
    )
    .bind(w.org)
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(users, 0);
}

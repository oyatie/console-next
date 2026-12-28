// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// regression: our recovery could not reopen a company whose last owner has left, for the login recovered was refused the
/// registering of its passkey; and it could name nobody where everybody with a passkey has a role.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_recovered_company_is_handed_to_somebody_with_roles(owner: PgPool) {
    let w = last_owner(owner, "2026-01-31").await;
    let lead = w.colleague("HR lead").await;
    SoftKey::enroll(&w.owner, w.fx.org_a, lead).await;
    w.administers_access(lead).await;

    let code = BootstrapCredentialStore::default()
        .reset_credentials_for_user(
            &w.owner,
            w.fx.user_a,
            *w.fx.user_a.as_uuid(),
            w.fx.org_a,
            OffsetDateTime::now_utc(),
            Duration::minutes(10),
        )
        .await
        .unwrap();
    let mut session = enrolment::complete_otp_passkey_enrolment(&w.app, code.token.as_str()).await;
    let token = session.access_token.clone();
    let (status, refused) = w.call("GET", "/api/v1/users", &token, None).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{refused}");
    assert_eq!(refused["error"]["code"], "owner_handover_only");

    let (_, read) = w.call("GET", OPS, &token, None).await;
    let candidates = read["candidates"].as_array().expect("candidates");
    assert!(
        candidates
            .iter()
            .any(|one| one["account_id"] == json!(lead)),
        "{read}"
    );
    let start = Some(json!({ "identifier": session.sign_in_id }));
    let (_, start) = w
        .call("POST", "/api/v1/auth/passkey/login/start", &token, start)
        .await;
    let challenge = serde_json::from_value(start["challenge"].clone()).unwrap();
    let credential = session
        .authenticator
        .do_authentication(enrolment::ORIGIN.parse().unwrap(), challenge)
        .unwrap();
    let step_up = json!({ "ceremony_id": start["ceremony_id"], "credential": credential });
    let body = json!({ "account_id": lead, "step_up": step_up });
    let (status, named) = w.call("POST", HOLDERS, &token, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{named}");
    let roles: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM access_grants WHERE account_id = $1 AND status = 'ACTIVE'",
    )
    .bind(lead.as_uuid())
    .fetch_one(&w.owner)
    .await
    .unwrap();
    assert_eq!(roles, 1, "the role stays beside it");
}

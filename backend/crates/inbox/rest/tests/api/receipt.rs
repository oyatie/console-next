// SPDX-License-Identifier: LicenseRef-Proprietary
//! A legal notice's receipt: person-scoped and confirmed only with a fresh passkey step-up.

use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn inbox_receipt_flow_is_person_scoped_and_passkey_gated(pool: PgPool) {
    let signing_key = SigningKey::generate();
    let private_pem = signing_key.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public_key_pem = signing_key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();

    let user_a = UserId::new();
    let user_b = UserId::new();
    seed_user(&pool, user_a, "Employee A", &["ADMIN"]).await;
    seed_user(&pool, user_b, "Employee B", &["ADMIN"]).await;

    // Seed a legal notice for A via the write port (owner pool, scoped to sae).
    let doc = console_platform_request_context::scope_org(OrgId::one(), async {
        PgInboxStore::new(pool.clone())
            .emit_inbox_doc(legal_notice_to(user_a))
            .await
    })
    .await
    .expect("emit legal notice to A");

    let verifier = JwtVerifier::from_es256_public_pem(
        JwtSettings {
            issuer: TEST_ISSUER.to_owned(),
            audience: TEST_AUDIENCE.to_owned(),
            access_token_ttl: Duration::minutes(15),
        },
        public_key_pem.as_bytes(),
    )
    .unwrap();
    let rt_pool = runtime_role_pool(&pool).await;
    let service = router(
        InboxRestState::new(PgInboxStore::new(rt_pool), Some(verifier))
            .with_passkey_step_up(Some(passkey_service())),
    );
    let token_a = issue_token(
        &pool,
        private_pem.as_bytes(),
        public_key_pem.as_bytes(),
        user_a,
        &["ADMIN"],
    )
    .await;
    let token_b = issue_token(
        &pool,
        private_pem.as_bytes(),
        public_key_pem.as_bytes(),
        user_b,
        &["ADMIN"],
    )
    .await;

    // A lists action-required: sees exactly its own locked legal notice.
    let list = get_json(
        service.clone(),
        "/api/v1/me/inbox-docs?filter=action",
        &token_a,
    )
    .await;
    assert_eq!(list.status, StatusCode::OK, "{:?}", list.json);
    let items = list.json["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"].as_str().unwrap(), doc.id.to_string());
    assert_eq!(items[0]["locked"].as_bool(), Some(true));

    // A reads the locked doc: metadata yes, body withheld, not auto-confirmed.
    let locked = get_json(
        service.clone(),
        &format!("/api/v1/me/inbox-docs/{}", doc.id),
        &token_a,
    )
    .await;
    assert_eq!(locked.status, StatusCode::OK, "{:?}", locked.json);
    assert_eq!(locked.json["locked"].as_bool(), Some(true));
    assert!(
        locked.json.get("payload").is_none(),
        "a locked legal notice must not disclose its body"
    );

    // B cannot read A's doc -> 404 (deny-by-omission).
    let cross_read = get_json(
        service.clone(),
        &format!("/api/v1/me/inbox-docs/{}", doc.id),
        &token_b,
    )
    .await;
    assert_eq!(cross_read.status, StatusCode::NOT_FOUND);

    // Confirm without a step-up -> 428 precondition required.
    let no_stepup = post_json(
        service.clone(),
        &format!("/api/v1/me/inbox-docs/{}/confirm-receipt", doc.id),
        &token_a,
        json!({}),
    )
    .await;
    assert_eq!(
        no_stepup.status,
        StatusCode::PRECONDITION_REQUIRED,
        "{:?}",
        no_stepup.json
    );
    assert_eq!(no_stepup.json["error"]["code"], "passkey_step_up_required");

    // B cannot confirm A's receipt even WITH B's own valid step-up -> 404.
    let b_stepup = fresh_step_up(&pool, user_b, "Employee B").await;
    let cross_confirm = post_json(
        service.clone(),
        &format!("/api/v1/me/inbox-docs/{}/confirm-receipt", doc.id),
        &token_b,
        json!({ "step_up": b_stepup }),
    )
    .await;
    assert_eq!(
        cross_confirm.status,
        StatusCode::NOT_FOUND,
        "B cannot forge A's legal receipt: {:?}",
        cross_confirm.json
    );

    // A confirms its own receipt with a fresh step-up -> 200, unlocked.
    let a_stepup = fresh_step_up(&pool, user_a, "Employee A").await;
    let confirmed = post_json(
        service.clone(),
        &format!("/api/v1/me/inbox-docs/{}/confirm-receipt", doc.id),
        &token_a,
        json!({ "step_up": a_stepup.clone() }),
    )
    .await;
    assert_eq!(confirmed.status, StatusCode::OK, "{:?}", confirmed.json);

    // A spent assertion is a refused step-up, not an expired token: no client renews and resends it.
    let replayed = post_json(
        service.clone(),
        &format!("/api/v1/me/inbox-docs/{}/confirm-receipt", doc.id),
        &token_a,
        json!({ "step_up": a_stepup }),
    )
    .await;
    assert_eq!(
        replayed.status,
        StatusCode::UNAUTHORIZED,
        "{:?}",
        replayed.json
    );
    assert_eq!(replayed.json["error"]["code"], "passkey_step_up_failed");
    assert_eq!(confirmed.json["locked"].as_bool(), Some(false));
    assert_eq!(
        confirmed.json["confirmed_by"].as_str().unwrap(),
        user_a.to_string()
    );

    // Body is now disclosed on read.
    let unlocked = get_json(
        service.clone(),
        &format!("/api/v1/me/inbox-docs/{}", doc.id),
        &token_a,
    )
    .await;
    assert!(
        unlocked.json.get("payload").is_some(),
        "body is disclosed after receipt: {:?}",
        unlocked.json
    );

    // Idempotent re-confirm with a new step-up -> 200, same stamp.
    let a_stepup2 = fresh_step_up(&pool, user_a, "Employee A").await;
    let again = post_json(
        service.clone(),
        &format!("/api/v1/me/inbox-docs/{}/confirm-receipt", doc.id),
        &token_a,
        json!({ "step_up": a_stepup2 }),
    )
    .await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json["confirmed_at"], confirmed.json["confirmed_at"]);

    // Unauthenticated request is rejected.
    let anon = service
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/v1/me/inbox-docs")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(anon.status(), StatusCode::UNAUTHORIZED);
}

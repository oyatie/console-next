// SPDX-License-Identifier: LicenseRef-Proprietary
//! An act stays readable after the account behind it went with its company.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_act_of_an_erased_account_stays_readable_and_is_marked(pool: PgPool) {
    let signing_key = SigningKey::generate();
    let private_pem = signing_key.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public_key_pem = signing_key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let reader = UserId::new();
    let branch = seed_branch(&pool, "Region", "Branch").await.unwrap();
    seed_user_with_branch(&pool, reader, "ADMIN", branch)
        .await
        .unwrap();
    let token = issue_token(
        &pool,
        private_pem.as_bytes(),
        public_key_pem.as_bytes(),
        reader,
        vec!["ADMIN".to_owned()],
        vec![branch],
    )
    .await
    .unwrap();
    let gone = UserId::new();
    let company = seed_org(&pool, "erased-since").await.unwrap();
    sqlx::query(
        "INSERT INTO users (id, display_name, org_id) VALUES ($1, 'Group administrator', $2)",
    )
    .bind(*gone.as_uuid())
    .bind(*company.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    for (actor, target) in [(reader, "still-here"), (gone, "erased-since")] {
        insert_audit(&pool, Some(actor), "approval", target, branch)
            .await
            .unwrap();
    }
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(*gone.as_uuid())
        .execute(&pool)
        .await
        .unwrap();

    let service = build_router(app_state(pool.clone(), public_key_pem).unwrap());
    let request = Request::builder()
        .uri("/api/audit?target_type=approval")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let response = service.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let json: Value = serde_json::from_slice(&body).unwrap();
    let items = json["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{json}");
    for item in items {
        let erased = item["target_id"] == "erased-since";
        let actor = if erased { gone } else { reader };
        assert_eq!(item["actor"], actor.to_string());
        assert_eq!(item["actor_erased"], erased, "{item}");
    }
}

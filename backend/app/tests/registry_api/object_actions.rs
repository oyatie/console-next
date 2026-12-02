// SPDX-License-Identifier: LicenseRef-Proprietary
//! The object action catalog and its passkey-gated executor.

use super::*;
use console_platform_test_support::soft_passkey::SoftKey;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn object_action_catalog_and_executor_are_governed(pool: PgPool) {
    let signing_key = SigningKey::generate();
    let private_pem = signing_key.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public_key_pem = signing_key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let branch = seed_branch(&pool, "Action Region", "Action Branch").await;
    let admin = seed_user_with_branch(&pool, "ADMIN", branch).await;
    let equipment = seed_equipment(
        &pool,
        branch,
        EquipmentFixture::new("AFO25-0290", "290", "임대", "좌식", "2.5T"),
    )
    .await;

    let admin_token = issue_token(
        &pool,
        private_pem.as_bytes(),
        public_key_pem.as_bytes(),
        admin,
        vec!["ADMIN".to_owned()],
        vec![branch],
    )
    .await
    .unwrap();
    let service = build_router(app_state(pool.clone(), public_key_pem, &private_pem).unwrap());

    let catalog = get_json(
        service.clone(),
        &format!("/api/v1/object-actions/catalog?object_type=equipment&object_id={equipment}"),
        &admin_token,
    )
    .await;
    assert_eq!(catalog.status, StatusCode::OK, "{:?}", catalog.json);
    assert_eq!(catalog.json["object_type"], "equipment");
    assert_eq!(
        catalog.json["actions"][0]["action_id"],
        "equipment.update_profile"
    );
    assert_eq!(catalog.json["actions"][0]["requires_passkey_step_up"], true);
    assert!(
        catalog.json["actions"][0]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .any(|field| field["field_key"] == "status" && field["field_type"] == "select"),
        "{:?}",
        catalog.json["actions"][0]["fields"]
    );

    let rejected = post_json(
        service.clone(),
        "/api/v1/object-actions/execute",
        &admin_token,
        serde_json::json!({
            "action_id": "equipment.update_profile",
            "object_type": "equipment",
            "object_id": equipment,
            "input": {
                "status": "spare"
            }
        }),
    )
    .await;
    assert_eq!(
        rejected.status,
        StatusCode::PRECONDITION_REQUIRED,
        "{:?}",
        rejected.json
    );
    assert_eq!(rejected.json["error"]["code"], "passkey_step_up_required");

    // Another person's passkey is a refused step-up, not an expired token: no client renews and resends it.
    let other = seed_user_with_branch(&pool, "MEMBER", branch).await;
    let mut other_key = SoftKey::enroll(&pool, OrgId::one(), other).await;
    let refused = post_json(
        service,
        "/api/v1/object-actions/execute",
        &admin_token,
        serde_json::json!({
            "action_id": "equipment.update_profile",
            "object_type": "equipment",
            "object_id": equipment,
            "input": {
                "status": "spare"
            },
            "step_up": other_key.step_up(&pool).await
        }),
    )
    .await;
    assert_eq!(
        refused.status,
        StatusCode::UNAUTHORIZED,
        "{:?}",
        refused.json
    );
    assert_eq!(refused.json["error"]["code"], "passkey_step_up_failed");

    let audit_count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM audit_events WHERE action = 'equipment.update'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(audit_count, 0, "rejected action must not write audit");
}

// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn equipment_lookup_and_autocomplete_are_branch_scoped(pool: PgPool) {
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) SELECT $1,'equipment',true,'equipment test' WHERE NOT EXISTS (SELECT 1 FROM tenant_module_enrollments WHERE org_id=$1 AND module_key='equipment')")
        .bind(OrgId::one().as_uuid()).execute(&pool).await.unwrap();
    let signing_key = SigningKey::generate();
    let private_pem = signing_key.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public_key_pem = signing_key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let branch_id = seed_branch(&pool, "Equipment Region", "Equipment Branch").await;
    let other_branch_id = seed_branch(&pool, "Equipment Other Region", "Equipment Other").await;
    let receptionist = UserId::new();
    seed_user_with_branch(&pool, receptionist, "RECEPTIONIST", branch_id).await;
    seed_equipment_record(&pool, branch_id, "290", "TEST-25").await;
    seed_equipment_record(&pool, branch_id, "291", "GTS30DE").await;
    seed_equipment_record(&pool, other_branch_id, "290", "SHOULD_NOT_LEAK").await;
    let token = issue_token(
        &pool,
        private_pem.as_bytes(),
        public_key_pem.as_bytes(),
        receptionist,
        vec!["RECEPTIONIST".to_owned()],
        vec![branch_id],
    )
    .await
    .unwrap();
    let service = build_router(
        app_state(
            console_platform_test_support::runtime_role_pool(&pool).await,
            public_key_pem,
        )
        .unwrap(),
    );

    let lookup = get_json(
        service.clone(),
        "/api/v1/equipment/lookup?management_no=%23290",
        &token,
    )
    .await;
    assert_eq!(lookup.status, StatusCode::OK, "{:?}", lookup.json);
    assert_eq!(lookup.json["management_no"], "290");
    assert_eq!(lookup.json["model"], "TEST-25");
    assert_eq!(lookup.json["customer"]["name"], "Customer 290");
    assert_eq!(lookup.json["site"]["name"], "Site 290");

    let autocomplete = get_json(service, "/api/v1/equipment?q=29&limit=10", &token).await;
    assert_eq!(
        autocomplete.status,
        StatusCode::OK,
        "{:?}",
        autocomplete.json
    );
    let models = autocomplete.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["model"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(models, vec!["TEST-25", "GTS30DE"]);
}

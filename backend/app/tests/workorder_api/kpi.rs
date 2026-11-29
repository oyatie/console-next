// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn kpi_endpoint_is_jwt_authorized_and_branch_scoped(pool: PgPool) {
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'reporting',true,'kpi-scope')")
        .bind(OrgId::one().as_uuid()).execute(&pool).await.unwrap();
    let signing_key = SigningKey::generate();
    let private_pem = signing_key.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public_key_pem = signing_key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let branch_id = seed_branch(&pool, "KPI Region", "KPI Branch").await;
    let other_branch_id = seed_branch(&pool, "KPI Other Region", "KPI Test Bay C").await;
    let admin = UserId::new();
    let mechanic = UserId::new();
    seed_user_with_branch(&pool, admin, "ADMIN", branch_id).await;
    seed_user_with_branch(&pool, mechanic, "MECHANIC", branch_id).await;
    let equipment = seed_equipment_record(&pool, branch_id, "290", "TEST-25").await;
    let other_equipment = seed_equipment_record(&pool, other_branch_id, "777", "OTHER").await;
    let created_at = OffsetDateTime::parse("2026-06-12T08:00:00Z", &Rfc3339).unwrap();
    seed_kpi_completed_work_order(
        &pool,
        KpiWorkOrderFixture {
            branch_id,
            equipment,
            actor: admin,
            mechanic,
            request_no: "20260612-950",
            priority: "P1",
            created_at,
            approved_at: created_at + Duration::hours(8),
        },
    )
    .await;
    seed_kpi_completed_work_order(
        &pool,
        KpiWorkOrderFixture {
            branch_id: other_branch_id,
            equipment: other_equipment,
            actor: admin,
            mechanic,
            request_no: "20260612-951",
            priority: "P2",
            created_at,
            approved_at: created_at + Duration::hours(9),
        },
    )
    .await;

    let admin_token = issue_token(
        &pool,
        private_pem.as_bytes(),
        public_key_pem.as_bytes(),
        admin,
        vec!["ADMIN".to_owned()],
        vec![branch_id],
    )
    .await
    .unwrap();
    let mechanic_token = issue_token(
        &pool,
        private_pem.as_bytes(),
        public_key_pem.as_bytes(),
        mechanic,
        vec!["MECHANIC".to_owned()],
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

    let denied = get_json(
        service.clone(),
        "/api/v1/kpi?period=2026-06-01..2026-07-01&scope=company",
        &mechanic_token,
    )
    .await;
    assert_eq!(denied.status, StatusCode::FORBIDDEN, "{:?}", denied.json);

    // The KPI Excel export exposes the same KpiRead-gated data, so a role without
    // KpiRead (mechanic) must be denied there too, not only on the JSON endpoint.
    let export_denied = get_json(
        service.clone(),
        "/api/v1/exports/kpi?period=2026-06-01..2026-07-01&scope=company",
        &mechanic_token,
    )
    .await;
    assert_eq!(
        export_denied.status,
        if cfg!(feature = "reporting") {
            StatusCode::FORBIDDEN
        } else {
            StatusCode::NOT_FOUND
        },
        "{:?}",
        export_denied.json
    );

    let report = get_json(
        service,
        "/api/v1/kpi?period=2026-06-01..2026-07-01&scope=company",
        &admin_token,
    )
    .await;
    assert_eq!(report.status, StatusCode::OK, "{:?}", report.json);
    let company = report.json["rollups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|rollup| rollup["scope"]["kind"] == "company")
        .unwrap();
    assert_eq!(company["completed_count"], 1);
    assert_eq!(company["weighted_completed_points"], 3);
    assert_eq!(
        report.json["rollups"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|rollup| rollup["scope"]["kind"] == "branch")
            .count(),
        1
    );
    assert_eq!(company["inspection_schedule_due_count"], 0);
    assert_eq!(company["inspection_schedule_completed_count"], 0);
    assert_eq!(
        company["inspection_plan_completion_bps"],
        serde_json::Value::Null
    );
    assert!(
        !report.json["unavailable_metrics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|metric| metric["metric"] == "inspection_plan_completion_rate")
    );
    // P1 acceptance is now computed from the p1_dispatch* source tables (present
    // in this migration set), so it is no longer reported as unavailable; with no
    // dispatches seeded the rate is null and the counts are zero.
    assert_eq!(company["p1_dispatch_count"], 0);
    assert_eq!(company["p1_accepted_count"], 0);
    assert_eq!(company["p1_acceptance_bps"], serde_json::Value::Null);
    assert!(
        !report.json["unavailable_metrics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|metric| metric["metric"] == "p1_acceptance_rate")
    );
}

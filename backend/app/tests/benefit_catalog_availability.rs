// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "support/http.rs"]
mod http;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn catalog_availability_matches_the_installed_module(pool: sqlx::PgPool) {
    use ::http::StatusCode;
    let (org, admin) = http::tenant(&pool, &["SUPER_ADMIN"]).await;
    let ctx = http::ctx(&pool, org, admin, &["SUPER_ADMIN"], None).await;
    #[cfg(feature = "benefit")]
    assert!(
        ctx.call("GET", "/api/v1/benefit-catalog/items", None)
            .await
            .0
            == StatusCode::FORBIDDEN,
        "installing the catalog must not activate tenants"
    );
    sqlx::query("INSERT INTO tenant_module_enrollments (org_id,module_key,enabled,change_ref) VALUES ($1,'benefits',true,'test-enrollment') ON CONFLICT DO NOTHING")
        .bind(org).execute(&pool).await.unwrap();
    let (status, projection) = ctx.call("GET", "/api/v1/me/authz", None).await;
    assert_eq!(status, StatusCode::OK, "{projection}");
    for cap in ["served_benefit_catalog", "served_benefit_catalog_manage"] {
        let present = projection["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["feature"] == cap);
        assert_eq!(present, cfg!(feature = "benefit"), "{cap}");
    }
    let (status, body) = ctx.call("GET", "/api/v1/benefit-catalog/items", None).await;
    let expected = if cfg!(feature = "benefit") {
        StatusCode::OK
    } else {
        StatusCode::NOT_FOUND
    };
    assert_eq!(status, expected, "{body}");
    #[cfg(feature = "benefit")]
    {
        sqlx::query("INSERT INTO tenant_setting_overrides(org_id,key,value,effective_from,set_by,reason_code) VALUES ($1,'module.benefits.enabled','false',clock_timestamp(),$2,'operator_option')")
            .bind(org).bind(admin.as_uuid()).execute(&pool).await.unwrap();
        let (status, projection) = ctx.call("GET", "/api/v1/me/authz", None).await;
        assert_eq!(status, StatusCode::OK);
        assert!(
            !projection["capabilities"]
                .as_array()
                .unwrap()
                .iter()
                .any(|c| c["feature"]
                    .as_str()
                    .is_some_and(|v| v.starts_with("served_benefit_catalog")))
        );
        assert_eq!(
            ctx.call("GET", "/api/v1/benefit-catalog/items", None)
                .await
                .0,
            StatusCode::FORBIDDEN
        );
        assert_eq!(
            ctx.call(
                "POST",
                "/api/v1/benefit-catalog/items",
                Some(serde_json::json!({}))
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
    }
}

#[cfg(feature = "benefit")]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn executive_can_inspect_catalog_but_has_no_management_capability(pool: sqlx::PgPool) {
    use ::http::StatusCode;
    let (org, viewer) = http::tenant(&pool, &["EXECUTIVE"]).await;
    sqlx::query("INSERT INTO tenant_module_enrollments (org_id,module_key,enabled,change_ref) VALUES ($1,'benefits',true,'test-enrollment') ON CONFLICT DO NOTHING")
        .bind(org).execute(&pool).await.unwrap();
    let ctx = http::ctx(&pool, org, viewer, &["EXECUTIVE"], None).await;
    let (status, projection) = ctx.call("GET", "/api/v1/me/authz", None).await;
    assert_eq!(status, StatusCode::OK, "{projection}");
    let caps = projection["capabilities"].as_array().unwrap();
    let read = caps
        .iter()
        .find(|cap| cap["feature"] == "served_benefit_catalog")
        .unwrap();
    assert_eq!(read["branch_scope"], serde_json::json!({"kind":"all"}));
    assert!(
        !caps
            .iter()
            .any(|cap| cap["feature"] == "served_benefit_catalog_manage")
    );
    let (status, body) = ctx.call("GET", "/api/v1/benefit-catalog/items", None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = ctx.call("POST", "/api/v1/benefit-catalog/items", Some(serde_json::json!({
        "scope":{"scope_type":"ORG"},"category":"extra","name":"Transit","costLabel":"Monthly","coverageLabel":"Branch staff"
    }))).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
}

//! The MVP build (docs/ops/mvp-build.md) serves no route of a module compiled
//! out of it: an authenticated GET answers 404, with or without the SPA
//! fallback, while the MVP surface on the same router still answers. Each probe
//! is compiled in only when its module's feature is off, so the file holds in
//! every feature combination and is empty under `full`.

use std::sync::Arc;

use console_app::CONFIGURED_ROUTE_SURFACES;
use http::StatusCode;
use p256::ecdsa::SigningKey;
use p256::elliptic_curve::Generate;
use p256::pkcs8::{EncodePrivateKey, EncodePublicKey, LineEnding};
use sqlx::PgPool;

#[cfg(feature = "mvp")]
#[path = "mvp_build_surface/enterprise.rs"]
mod enterprise;
#[path = "mvp_build_surface/harness.rs"]
mod harness;
use harness::{admin_token, get, router};

type TestError = Box<dyn std::error::Error + Send + Sync>;

#[cfg(feature = "mvp")]
#[test]
fn mvp_includes_the_promoted_route_surfaces() {
    for surface_name in [
        "payroll",
        "leave",
        "inbox",
        "notifications",
        "benefit",
        "compliance-catalog",
        "sales-internal",
        "equipment-3r",
        "inspection",
        "notices",
        if cfg!(feature = "support") {
            "support"
        } else {
            "support-desk"
        },
        "evaluation",
        "calendar",
        "consulting",
        "integrity",
        "collaboration",
        "reporting-boards",
    ] {
        assert!(
            CONFIGURED_ROUTE_SURFACES
                .iter()
                .any(|s| s.name == surface_name),
            "mvp must include {surface_name} route surface"
        );
    }
}

/// (module feature, its route surface name, a GET path it serves when compiled in).
const COMPILED_OUT: &[(&str, &str, &str)] = &[
    #[cfg(not(feature = "compliance"))]
    (
        "compliance",
        "compliance",
        "/api/v1/audit-streams/ceo-covert/events",
    ),
    #[cfg(not(feature = "compliance"))]
    (
        "compliance",
        "compliance",
        "/api/v1/location-consents/ledger.csv",
    ),
    #[cfg(not(feature = "integrity"))]
    ("integrity", "integrity", "/api/v1/integrity/findings"),
    #[cfg(not(feature = "polls"))]
    ("polls", "collaboration", "/api/v1/collaboration/polls"),
    #[cfg(not(feature = "reporting"))]
    ("reporting", "reporting", "/api/v1/ops/summary"),
    #[cfg(not(feature = "reporting-boards"))]
    ("reporting-boards", "reporting-boards", "/api/v1/kpi"),
    #[cfg(not(feature = "sales-internal"))]
    ("sales-internal", "sales-internal", "/api/v1/sales/listings"),
    #[cfg(not(feature = "sales"))]
    ("sales", "sales", "/api/v1/storefront/listings"),
    #[cfg(not(feature = "attendance"))]
    ("attendance", "attendance", "/api/v1/attendance/exceptions"),
    #[cfg(not(feature = "payroll"))]
    ("payroll", "payroll", "/api/v1/payroll/runs"),
    #[cfg(not(feature = "leave"))]
    ("leave", "leave", "/api/v2/me/leave"),
    #[cfg(not(feature = "inbox"))]
    ("inbox", "inbox", "/api/v1/me/inbox-docs"),
    #[cfg(not(feature = "notifications"))]
    ("notifications", "notifications", "/api/v1/me/notifications"),
    #[cfg(not(feature = "inventory"))]
    ("inventory", "inventory", "/api/v1/inventory/items"),
    #[cfg(not(feature = "workorder"))]
    ("workorder", "workorder", "/api/v1/work-orders"),
    #[cfg(not(feature = "dispatch"))]
    ("dispatch", "dispatch", "/api/v1/console/dispatch/queue"),
    #[cfg(not(feature = "financial"))]
    (
        "financial",
        "financial",
        "/api/v1/financial/purchase-requests",
    ),
    #[cfg(not(feature = "mail"))]
    ("mail", "comms", "/api/v1/mail/account"),
    #[cfg(not(feature = "workspace"))]
    (
        "workspace",
        "workflow-studio",
        "/api/v1/workflow-studio/catalog",
    ),
];

// Two names on purpose: the database runner runs a test under the default
// features the release image ships only when the `full` build lacks it.
#[cfg(feature = "full")]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn compiled_out_module_routes_answer_404_and_mvp_routes_answer(
    pool: PgPool,
) -> Result<(), TestError> {
    build_surface(pool).await
}

#[cfg(not(feature = "full"))]
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_shipped_build_answers_404_off_its_modules_and_lists_readiness_by_its_routes(
    pool: PgPool,
) -> Result<(), TestError> {
    build_surface(pool).await
}

async fn build_surface(pool: PgPool) -> Result<(), TestError> {
    let signing_key = SigningKey::generate();
    let private_pem = signing_key.to_pkcs8_pem(LineEnding::LF)?.to_string();
    let public_pem = signing_key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)?;
    let token = admin_token(&pool, &private_pem, &public_pem).await?;
    let runtime = console_platform_test_support::runtime_role_pool(&pool).await;

    // Production serves the SPA as the fallback: a compiled-out API path must
    // still be a JSON 404, never index.html.
    let dist = std::env::temp_dir().join(format!("mvp-dist-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dist)?;
    std::fs::write(dist.join("index.html"), "<!doctype html><title>spa</title>")?;
    let dist: Arc<std::path::Path> = dist.into();

    for (web_dist, approvals) in [(None, false), (Some(&*dist), true)] {
        let app = router(runtime.clone(), public_pem.clone(), web_dist, approvals)?;
        #[cfg(feature = "mvp")]
        if approvals {
            enterprise::check(&app).await?;
        }
        // Control: the MVP org surface is mounted on this very router.
        let (status, body) = get(&app, "/api/v1/org-units", &token).await?;
        assert_ne!(status, StatusCode::NOT_FOUND, "MVP route missing: {body}");
        let (status, body) = get(&app, "/api/v1/onboarding/modules", &token).await?;
        assert_eq!(status, StatusCode::OK, "{body}");
        let modules: serde_json::Value = serde_json::from_str(&body)?;
        assert!(modules.as_array().is_some_and(|modules| {
            modules
                .iter()
                .any(|m| m["key"] == "payroll" && m["ready"] == cfg!(feature = "payroll"))
        }));
        for (key, ready) in [
            ("approvals", approvals),
            (
                "approval_submission",
                approvals && cfg!(feature = "workspace"),
            ),
            ("personal_location", cfg!(feature = "compliance")),
            // This tenant has no work-orders module, which serves dispatch offers.
            ("dispatch_offers", false),
        ] {
            assert!(
                modules.as_array().is_some_and(|items| items
                    .iter()
                    .any(|item| item["key"] == key && item["ready"] == ready)),
                "{key} readiness must match this binary, its release toggle and the tenant's modules"
            );
        }
        for (path, compiled) in [
            (
                "/api/v1/location-consent/status",
                cfg!(feature = "compliance"),
            ),
            (
                "/api/v1/me/dispatch-offers",
                cfg!(feature = "workorder-dispatch"),
            ),
            (
                "/api/v1/workflow-studio/submittable-definitions",
                cfg!(feature = "workspace"),
            ),
        ] {
            let (status, _) = get(&app, path, &token).await?;
            assert_eq!(
                status == StatusCode::NOT_FOUND,
                !compiled,
                "{path}: {status}"
            );
        }
        #[cfg(feature = "mvp")]
        {
            let (status, body) = get(&app, "/api/v1/payroll/payslips/me", &token).await?;
            assert_eq!(status, StatusCode::OK, "{body}");
            let (status, body) = get(&app, "/api/v1/me/inbox-docs?filter=payslip", &token).await?;
            assert_eq!(status, StatusCode::OK, "{body}");
            // Notifications require explicit tenant enrollment; unenrolled tenants get 403 module_disabled.
            let (status, body) = get(&app, "/api/v1/me/notifications", &token).await?;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
            let err: serde_json::Value = serde_json::from_str(&body)?;
            assert_eq!(err["error"]["code"], "module_disabled", "{body}");
            let (status, authz_body) = get(&app, "/api/v1/me/authz", &token).await?;
            assert_eq!(status, StatusCode::OK, "{authz_body}");
            let authz: serde_json::Value = serde_json::from_str(&authz_body)?;
            let caps = authz["capabilities"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert!(
                !caps
                    .iter()
                    .any(|c| c["feature"].as_str() == Some("served_notification_center")),
                "unenrolled tenant must not advertise served_notification_center: {authz_body}"
            );
            let (status, body) = get(&app, "/api/v2/leave/requests", &token).await?;
            assert_eq!(status, StatusCode::OK, "{body}");
            let (status, body) = get(&app, "/api/v2/me/leave", &token).await?;
            assert_ne!(
                status,
                StatusCode::NOT_FOUND,
                "leave self route missing: {body}"
            );
        }
        for (module, _, path) in COMPILED_OUT {
            let (status, body) = get(&app, path, &token).await?;
            assert_eq!(
                status,
                StatusCode::NOT_FOUND,
                "{module} is compiled out, so {path} must 404 (spa={}): {body}",
                web_dist.is_some()
            );
            assert!(
                !body.contains("<!doctype html>"),
                "{path} fell through to the SPA"
            );
        }
    }
    #[cfg(feature = "mvp")]
    {
        sqlx::query(
            "INSERT INTO tenant_module_enrollments (org_id, module_key, enabled, change_ref) \
             VALUES ($1, 'notifications', true, 'mvp-surface-test')",
        )
        .bind(console_kernel_core::OrgId::one().as_uuid())
        .execute(&pool)
        .await?;
        let app = router(runtime, public_pem, None, false)?;
        let (status, body) = get(&app, "/api/v1/me/notifications", &token).await?;
        assert_eq!(status, StatusCode::OK, "{body}");
        let (status, authz_body) = get(&app, "/api/v1/me/authz", &token).await?;
        assert_eq!(status, StatusCode::OK, "{authz_body}");
        let authz: serde_json::Value = serde_json::from_str(&authz_body)?;
        let caps = authz["capabilities"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        assert!(
            caps.iter()
                .any(|c| c["feature"].as_str() == Some("served_notification_center")),
            "enrolled tenant must advertise served_notification_center: {authz_body}"
        );
    }
    std::fs::remove_dir_all(&*dist)?;
    Ok(())
}

#[test]
fn compiled_out_modules_list_no_route_surface() {
    for (module, surface_name, _) in COMPILED_OUT {
        assert!(
            !CONFIGURED_ROUTE_SURFACES
                .iter()
                .any(|surface| surface.name == *surface_name),
            "{module} is compiled out but still lists a route surface"
        );
    }
}

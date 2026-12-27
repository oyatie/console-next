// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A domain the previous release cannot read stays out of role lines until its
//! screen is released: that release fails to list roles holding such a line.

mod support;

use axum::body::{Body, to_bytes};
use axum::http::{Method, Request, StatusCode, header};
use console_platform_access::AccessService;
use console_platform_access_rest::{AccessRestState, router};
use console_platform_authz::access::Domain;
use serde_json::{Value, json};
use sqlx::PgPool;
use support::{World, world};
use tower::ServiceExt;

async fn call(
    w: &World,
    held: &[Domain],
    method: Method,
    uri: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let service = AccessService::new(w.rt.clone(), None).with_held_domains(held.to_vec());
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .header(
            header::AUTHORIZATION,
            format!("Bearer {}", w.token(w.ops).await),
        )
        .header(header::CONTENT_TYPE, "application/json")
        .body(body.map_or_else(Body::empty, |b| Body::from(b.to_string())))
        .unwrap();
    let response = router(AccessRestState::new(service, Some(w.verifier.clone())))
        .oneshot(request)
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn held_domains_are_not_grantable_until_released(pool: PgPool) {
    let w = world(pool).await;
    let held = [Domain::Integrity, Domain::Leave];
    let (_, catalog) = call(&w, &held, Method::GET, "/api/v1/access/catalog", None).await;
    let grantable = |domain: &str| {
        catalog["domains"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["domain"] == domain)
            .unwrap()["grantable"]
            .clone()
    };
    assert_eq!(
        (grantable("integrity"), grantable("leave"), grantable("org")),
        (json!(false), json!(false), json!(true))
    );

    let org = json!({ "domain": "org", "levels": ["view"] });
    for line in [
        json!({ "domain": "integrity", "levels": ["view"] }),
        json!({ "domain": "leave", "levels": ["approve"] }),
    ] {
        let create = json!({ "name_ko": "Held domain role", "lines": [org, line] });
        let (status, body) = call(
            &w,
            &held,
            Method::POST,
            "/api/v1/access/roles",
            Some(create),
        )
        .await;
        assert_eq!(
            (status, body["error"]["code"].clone()),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                json!("domain_not_grantable")
            ),
            "{body}"
        );
    }
    let (status, role) = call(
        &w,
        &held,
        Method::POST,
        "/api/v1/access/roles",
        Some(json!({ "name_ko": "Org reader", "lines": [org] })),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{role}");
    let edit = json!({ "expected_version": 1, "lines": [org, { "domain": "leave", "levels": ["approve"] }] });
    let uri = format!("/api/v1/access/roles/{}", role["id"].as_str().unwrap());
    let (status, body) = call(&w, &held, Method::PATCH, &uri, Some(edit.clone())).await;
    assert_eq!(
        (status, body["error"]["code"].clone()),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            json!("domain_not_grantable")
        ),
        "{body}"
    );
    let stored: i64 = sqlx::query_scalar("SELECT count(*) FROM access_role_lines WHERE org_id = $1 AND domain IN ('integrity', 'leave')")
        .bind(w.org)
        .fetch_one(&w.owner)
        .await
        .unwrap();
    assert_eq!(stored, 0, "a refused line is never written");

    let (status, body) = call(&w, &[], Method::PATCH, &uri, Some(edit)).await;
    assert_eq!(status, StatusCode::OK, "released: {body}");
    assert_eq!(
        body["lines"][1],
        json!({ "domain": "leave", "levels": ["approve"] })
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_catalog_names_only_lines_whose_screens_this_customer_has(pool: PgPool) {
    let w = world(pool).await;
    let at = |catalog: &Value, domain: &str| {
        let rows = catalog["domains"].as_array().unwrap();
        rows.iter().find(|d| d["domain"] == domain).unwrap()["enforced"].clone()
    };
    let uri = "/api/v1/access/catalog";
    let (_, catalog) = call(&w, &[Domain::Leave], Method::GET, uri, None).await;
    assert_eq!(at(&catalog, "leave"), json!([]), "held until its release");
    assert_eq!(at(&catalog, "order_read"), json!([]), "the module is off");
    assert_eq!(at(&catalog, "documents"), json!([]), "nothing asks for it");
    assert_eq!(
        at(&catalog, "support_access"),
        json!([{ "level": "approve", "scope_kinds": ["TENANT"] }])
    );
    sqlx::query("INSERT INTO tenant_module_enrollments (org_id, module_key, enabled, change_ref) VALUES ($1, 'work_orders', true, 'test')")
        .bind(w.org)
        .execute(&w.owner)
        .await
        .unwrap();
    let (_, catalog) = call(&w, &[], Method::GET, uri, None).await;
    assert_eq!(
        at(&catalog, "order_read"),
        json!([{ "level": "view", "scope_kinds": ["TENANT", "LEGAL_ENTITY", "WORKPLACE"] }])
    );
    assert_ne!(at(&catalog, "leave"), json!([]));
}

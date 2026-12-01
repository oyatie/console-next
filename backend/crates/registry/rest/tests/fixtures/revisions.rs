// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_observed_revision_accepts_only_one_write_and_refuses_stale_disposal(pool: PgPool) {
    console_platform_request_context::scope_org(OrgId::one(), async move {
    let h = Harness::new(&pool, "ADMIN").await;
    let (status, created) = h.send("POST", "/api/v1/equipment", Some(json_body(&json!({"equipment_no":"CFO25-8800","customer_name":"Depot","site_name":"West","status":"spare","specification":"Lift","ton_text":"2.5T"})))).await;
    assert_eq!(status, StatusCode::CREATED, "{created:?}");
    let path = format!("/api/v1/equipment/{}", created["id"].as_str().unwrap());
    let (_, detail) = h.send("GET", &path, None).await;
    let etag = format!("\"{}\"", detail["revision"].as_str().unwrap());
    let write = |method: &str, model: &str| {
        let request = Request::builder()
            .method(method)
            .uri(&path)
            .header(header::AUTHORIZATION, format!("Bearer {}", h.token))
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::IF_MATCH, &etag)
            .body(Body::from(json!({"model":model}).to_string()))
            .unwrap();
        h.service.clone().oneshot(request)
    };
    let (first, second) = tokio::join!(write("PATCH", "A"), write("PATCH", "B"));
    let mut codes = [first.unwrap().status(), second.unwrap().status()];
    codes.sort();
    assert_eq!(codes, [StatusCode::NO_CONTENT, StatusCode::CONFLICT]);
    assert_eq!(
        write("DELETE", "").await.unwrap().status(),
        StatusCode::CONFLICT
    );
    let (_, versions) = h.send("GET", &format!("{path}/versions"), None).await;
    assert_eq!(versions["items"].as_array().unwrap().len(), 2);
    }).await;
}

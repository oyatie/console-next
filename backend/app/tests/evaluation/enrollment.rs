// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn evaluation_routes_are_mounted_by_the_authenticated_app_router(pool: PgPool) {
    let fixture = Fixture::new(&pool).await;
    let router = build_router(
        app_state(runtime_role_pool(&pool).await, fixture.public_pem.clone()).unwrap(),
    );

    let (status, body) = send(&router, "GET", CYCLES, None, None).await;
    assert_eq!(
        status,
        StatusCode::UNAUTHORIZED,
        "app router must authenticate evaluation routes: {body}"
    );
    // A plain-text rejection leaves as the JSON error envelope (R23).
    assert_eq!(body["error"]["code"], "unauthorized");

    let (status, page) = send(&router, "GET", CYCLES, Some(&fixture.admin), None).await;
    assert_eq!(status, StatusCode::OK, "authorized evaluation read: {page}");
    assert_eq!(page["items"], json!([]));
    assert_eq!(page["total"], 0);
}
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn candidate_search_requires_tenant_enrollment_and_manage_authority(pool: PgPool) {
    let f = Fixture::new(&pool).await;
    let app =
        build_router(app_state(runtime_role_pool(&pool).await, f.public_pem.clone()).unwrap());
    let employee = seed_employee(&pool, OrgId::one(), "Foxtrot Person", "Team", 44).await;
    let user = UserId::from_uuid(Uuid::new_v4());
    let branch = seed_branch(&pool, OrgId::one(), "Foxtrot").await;
    seed_user(&pool, OrgId::one(), user, branch, "MEMBER").await;
    link_user_employee(&pool, OrgId::one(), user, employee).await;
    let path = "/api/v1/evaluation/enrollment-candidates?search=Foxtrot";
    let (status, people) = send(&app, "GET", path, Some(&f.admin), None).await;
    assert_eq!(status, StatusCode::OK, "{people}");
    assert_eq!(people[0]["id"], employee.to_string());
    let manager_path = format!("{path}&managers=true");
    let (status, managers) = send(&app, "GET", &manager_path, Some(&f.admin), None).await;
    assert_eq!(status, StatusCode::OK, "{managers}");
    assert_eq!(managers[0]["id"], user.to_string());
    assert_eq!(managers[0]["name"], "Foxtrot Person");
    let (status, _) = send(&app, "GET", path, Some(&f.manager), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    let (status, result) = send(&app, "GET", path, Some(&f.foreign_admin), None).await;
    assert_eq!(status, StatusCode::OK, "{result}");
    assert_eq!(result, json!([]));
    sqlx::query("INSERT INTO tenant_module_enrollments (org_id,module_key,enabled,change_ref) VALUES ($1,'evaluation',false,'withdraw-foreign-test')")
        .bind(ORG_B).execute(&pool).await.unwrap();
    let (status, _) = send(&app, "GET", path, Some(&f.foreign_admin), None).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    sqlx::query("UPDATE users SET is_active = false WHERE id = $1")
        .bind(user.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let (_, result) = send(&app, "GET", &manager_path, Some(&f.admin), None).await;
    assert_eq!(result, json!([]));
    let (_, result) = send(
        &app,
        "GET",
        &format!("{path}&offset=1"),
        Some(&f.admin),
        None,
    )
    .await;
    assert_eq!(result, json!([]));
}

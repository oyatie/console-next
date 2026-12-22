// SPDX-License-Identifier: LicenseRef-Proprietary
//! A department grant reaches its subtree only; a workplace grant reaches the people placed there.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_grant_reaches_its_subtree_only(pool: PgPool) {
    let mut w = world(pool).await;
    let dept = w.dept_x.clone();
    let team = w.holder("DEPARTMENT", Some(&dept)).await;
    let (total, ids) = roster(&team).await;
    assert_eq!((total, ids), (1, sorted(&[&w.a1])), "인사부 only");
    reads_ok(&team, &w.a1).await;
    reads_refused(&w, &team, &w.a2).await;
    reads_refused(&w, &team, &w.b1).await;
    let a1 = format!("/api/v1/employees/{}/lifecycle-events", w.a1);
    refused(
        &w.pool,
        &team,
        "POST",
        &a1,
        Some(transfer(&w.dept_y)),
        FORBIDDEN,
        "out_of_scope",
    )
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_grant_reaches_the_people_placed_there(pool: PgPool) {
    let mut w = world(pool).await;
    let (status, a) = w
        .ops
        .call("GET", &format!("/api/v1/employees/{}", w.a1), None)
        .await;
    assert_eq!(status, StatusCode::OK, "{a}");
    let wp: String = sqlx::query_scalar(
        "SELECT workplace_id::text FROM employment_assignments WHERE employee_id = $1::uuid",
    )
    .bind(&w.a1)
    .fetch_one(&w.pool)
    .await
    .unwrap();
    let site = w.holder("WORKPLACE", Some(&wp)).await;
    let (total, ids) = roster(&site).await;
    assert_eq!((total, ids), (2, sorted(&[&w.a1, &w.a2])), "본사's people");
    reads_refused(&w, &site, &w.b1).await;
}

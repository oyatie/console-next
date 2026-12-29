// SPDX-License-Identifier: LicenseRef-Proprietary
//! A scheduled change moved to another date is checked for that date, as its submission was.
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use super::fixture::{CHANGES, Tenant, code, day, tenant};
use super::hired_today::hired_on;

pub async fn redate(t: &Tenant, id: &str, on: &str) -> (StatusCode, Value) {
    let body = json!({"effectiveDate": on});
    let path = format!("{CHANGES}/{id}");
    t.ops.send("PATCH", &path, Some(body), false).await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scheduled_change_is_not_moved_to_a_date_it_would_be_refused_on(pool: PgPool) {
    let t = tenant(pool).await;
    let team = t.dept("Team", t.sites[1]).await;
    t.person("One", team, t.workplaces[1], "ACTIVE").await;
    hired_on(&t, team, t.workplaces[1], &day(5)).await;
    let ops = json!([{"op": "MOVE_ORG_UNIT", "orgUnitId": team, "parentId": t.sites[0]}]);
    let (_, scheduled) = t.change("REORG", team, ops, &day(7)).await;
    assert_eq!(scheduled["status"], "APPROVED", "{scheduled}");
    let id = scheduled["id"].as_str().unwrap();

    let (status, refused) = redate(&t, id, &day(5)).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(code(&refused), "preflight_blocked");
    assert_eq!(
        refused["error"]["reasons"],
        json!(["assignment_starts_on_move_date"])
    );
    assert_eq!(t.request(id).await["effectiveDate"], json!(day(7)));

    // A closed month warns, and the record keeps the check of its new date.
    sqlx::query(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
         VALUES ($1, 'payroll', $2::date, $2::date, 'Closed')",
    )
    .bind(t.org)
    .bind(day(9))
    .execute(&t.owner)
    .await
    .unwrap();
    let (status, moved) = redate(&t, id, &day(9)).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["effectiveDate"], json!(day(9)));
    let warned = &moved["preflight"]["warnings"][0]["code"];
    assert_eq!(warned, "FREEZE_WINDOW_REVIEW", "{moved}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn what_stops_a_change_on_either_date_does_not_stop_the_move(pool: PgPool) {
    let t = tenant(pool).await;
    let team = t.dept("Team", t.sites[0]).await;
    let ops = json!([{"op": "DISSOLVE_ORG_UNIT", "orgUnitId": team}]);
    let (_, scheduled) = t.change("DISSOLVE", team, ops, &day(3)).await;
    assert_eq!(scheduled["status"], "APPROVED", "{scheduled}");
    // Somebody joined since. A later day gives the time to move them.
    t.person("One", team, t.workplaces[0], "ACTIVE").await;
    let id = scheduled["id"].as_str().unwrap();
    let (status, moved) = redate(&t, id, &day(8)).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved["effectiveDate"], json!(day(8)));
    let blocks = &moved["preflight"]["blockers"][0]["code"];
    assert_eq!(blocks, "ORG_UNIT_ACTIVE_MEMBERS", "{moved}");
    assert_eq!(t.request(id).await["preflight"]["blockers"], json!([]));
}

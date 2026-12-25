// SPDX-License-Identifier: LicenseRef-Proprietary
//! A change dated ahead is refused on its date, with nobody watching: the check says so while
//! it is still a draft, with the person it is about.
use console_kernel_core::UserId;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use super::fixture::{CHANGES, Tenant, day, tenant};
use super::harness::user;
use super::hired_today::hired_on;
use super::org_change_fixtures::grant_levels;

async fn check(t: &Tenant, id: &str) -> Value {
    let path = format!("{CHANGES}/{id}/preflight");
    let (status, body) = t.ops.call("POST", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["preflight"].clone()
}

async fn redate(t: &Tenant, id: &str, on: &str) {
    let body = json!({"effectiveDate": on, "reason": "Another date"});
    let path = format!("{CHANGES}/{id}");
    let (status, body) = t.ops.send("PATCH", &path, Some(body), false).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// `person` goes to `unit` by an appointment of their own on `on`.
async fn appoint(t: &Tenant, person: Uuid, unit: Uuid, on: &str) {
    let body = json!({"event_type": "TRANSFER", "effective_date": on, "to_org_unit_id": unit, "comment": "Fixture"});
    let path = format!("/api/v1/employees/{person}/lifecycle-events");
    let (status, body) = t.ops.call("POST", &path, Some(body)).await;
    assert!(status.is_success(), "{status} {body}");
    assert!(t.events(person).await.iter().all(|e| e.1 == "SCHEDULED"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_dated_change_names_whom_it_will_be_refused_for(pool: PgPool) {
    let t = tenant(pool).await;
    let team = t.dept("Team", t.sites[1]).await;
    t.person("One", team, t.workplaces[1], "ACTIVE").await;
    let new = hired_on(&t, team, t.workplaces[1], &day(5)).await;
    // A name is read from the person record the employee is bound to.
    sqlx::query("SELECT console_bind_employee_person($1, $2)")
        .bind(t.org)
        .bind(new)
        .execute(&t.owner)
        .await
        .unwrap();
    let ops = json!([{"op": "MOVE_ORG_UNIT", "orgUnitId": team, "parentId": t.sites[0]}]);
    let id = t.draft("REORG", team, ops, &day(5)).await;

    // Whoever may not look people up is told that someone stops it, not who.
    let report = check(&t, &id).await;
    let blocker = &report["blockers"][0];
    assert_eq!(
        blocker["code"], "assignment_starts_on_move_date",
        "{report}"
    );
    assert_eq!(
        (&blocker["count"], blocker.get("people")),
        (&json!(1), None)
    );

    user(&t.owner, t.org, "MEMBER").await;
    let me = UserId::from_uuid(t.actor);
    grant_levels(&t.owner, me, "hr_basic", &["view"]).await;
    let report = check(&t, &id).await;
    let blocker = &report["blockers"][0];
    assert_eq!(blocker["people"][0]["employeeId"], json!(new), "{report}");
    assert_ne!(blocker["people"][0]["name"], "", "{report}");
    assert_eq!(blocker["people"].as_array().unwrap().len(), 1);

    let path = format!("{CHANGES}/{id}/submit");
    let (status, refused) = t.ops.send("POST", &path, Some(json!({})), false).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(
        refused["error"]["reasons"],
        json!(["assignment_starts_on_move_date"])
    );
    assert_eq!(t.request(&id).await["status"], "DRAFT");
}

/// A check that could not run to its end says so, and counts whom the change may reach.
fn assert_in_part(report: &Value, people: i64) {
    let warned = report["warnings"].as_array().unwrap();
    let part = warned.iter().find(|w| w["code"] == "CHECKED_IN_PART");
    assert!(part.is_some_and(|w| w["acknowledge"].is_null()), "{report}");
    assert_eq!(report["headcount"], people, "{report}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_appointment_blocks_a_dated_change_only_when_it_comes_after_it(pool: PgPool) {
    let t = tenant(pool).await;
    let (team, next, later) = (
        t.dept("Team", t.sites[0]).await,
        t.dept("Next", t.sites[0]).await,
        t.dept("Later", t.sites[0]).await,
    );
    let one = t.person("One", team, t.workplaces[0], "ACTIVE").await;
    appoint(&t, one, next, &day(5)).await;
    // Fits either way, so it never stands in the way.
    appoint(&t, one, later, &day(20)).await;
    let ops = json!([{"op": "REASSIGN_ORG_UNIT", "fromOrgUnit": team, "toOrgUnit": next,
                      "scope": {"company": "Co"}}]);
    let id = t.draft("REORG", team, ops, &day(7)).await;
    // By then, or earlier that same day, the appointment has moved them already.
    let report = check(&t, &id).await;
    assert_eq!(report["blockers"], json!([]));
    assert_in_part(&report, 1);
    redate(&t, &id, &day(5)).await;
    assert_eq!(check(&t, &id).await["blockers"], json!([]));

    redate(&t, &id, &day(3)).await;
    let report = check(&t, &id).await;
    assert_eq!(
        report["blockers"][0]["code"], "lifecycle_schedule_conflict",
        "{report}"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_closed_month_warns_about_a_dated_move_of_people_and_does_not_block_it(pool: PgPool) {
    let t = tenant(pool).await;
    let team = t.dept("Team", t.sites[1]).await;
    let sub = t.dept("Sub", team).await;
    for unit in [team, sub] {
        t.person("One", unit, t.workplaces[1], "ACTIVE").await;
    }
    sqlx::query(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
         VALUES ($1, 'payroll', $2::date, $2::date, 'Closed')",
    )
    .bind(t.org)
    .bind(day(5))
    .execute(&t.owner)
    .await
    .unwrap();
    let ops = json!([{"op": "MOVE_ORG_UNIT", "orgUnitId": team, "parentId": t.sites[0]}]);
    let id = t.draft("REORG", team, ops, &day(5)).await;
    // The month can be reopened before the date comes.
    let report = check(&t, &id).await;
    assert_eq!(report["blockers"], json!([]), "{report}");
    let warned = report["warnings"].as_array().unwrap();
    assert!(
        warned.iter().any(|w| w["code"] == "FREEZE_WINDOW_REVIEW"),
        "{report}"
    );
    assert_in_part(&report, 2);
}

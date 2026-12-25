// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two people changing one department: the second is told of the first before they submit, and
//! what happens when both are due on one day.
use console_app::org_change_schedule::apply_due_org_changes;
use console_kernel_core::UserId;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

use super::fixture::{CHANGES, Tenant, day, tenant, today};
use super::late::{approver, close, refusals, routed, submitted};
use super::redate::redate;

async fn check(t: &Tenant, id: &str) -> Value {
    let path = format!("{CHANGES}/{id}/preflight");
    let (status, body) = t.ops.call("POST", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["preflight"].clone()
}

fn others(report: &Value) -> Option<&Value> {
    let all = report["warnings"].as_array().unwrap();
    all.iter().find(|w| w["code"] == "OTHER_OPEN_CHANGE")
}

fn rename(unit: Uuid, name: &str) -> Value {
    json!([{"op": "RENAME_ORG_UNIT", "orgUnitId": unit, "name": name}])
}

fn reassign(from: Uuid, to: Uuid) -> Value {
    json!([{"op": "REASSIGN_ORG_UNIT", "fromOrgUnit": from, "toOrgUnit": to, "scope": {"company": "Co"}}])
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_check_names_another_open_change_on_the_same_department(pool: PgPool) {
    let t = tenant(pool).await;
    let team = t.dept("Team", t.sites[0]).await;
    let next = t.dept("Next", t.sites[0]).await;
    let far = t.dept("Far", t.sites[0]).await;
    sqlx::query("UPDATE users SET display_name = 'Writer' WHERE id = $1")
        .bind(*UserId::from_uuid(t.actor).as_uuid())
        .execute(&t.owner)
        .await
        .unwrap();
    let id = t.draft("REORG", team, reassign(team, next), &day(6)).await;
    // A draft nobody submitted changes nothing, so it is not named.
    t.draft("REORG", team, rename(team, "Draft"), &day(3)).await;
    assert_eq!(others(&check(&t, &id).await), None);

    let (_, first) = t
        .change("REORG", team, rename(team, "First"), &day(4))
        .await;
    // Another department, and one that only receives people from both, are nobody's conflict.
    t.change("REORG", far, rename(far, "Far 2"), &day(4)).await;
    t.change("REORG", far, reassign(far, next), &day(4)).await;
    let report = check(&t, &id).await;
    let warned = others(&report).unwrap();
    assert_eq!(warned["count"], 1, "{report}");
    assert_eq!(
        warned["changes"],
        json!([{"id": first["id"], "code": first["code"], "draftedByName": "Writer",
                "effectiveDate": day(4)}])
    );
    // It is not gone by reading it: the submission keeps it with the check that was read.
    let body = json!({"receipt": report["receipt"]});
    let path = format!("{CHANGES}/{id}/submit");
    let (status, sent) = t.ops.send("POST", &path, Some(body), false).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert!(others(&sent["preflight"]).is_some(), "{sent}");
}

/// Whoever decides reads what is open and closed on that day, not on the day it was submitted.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_in_approval_names_what_was_submitted_after_it(pool: PgPool) {
    let t = routed(pool).await;
    let team = t.dept("Team", t.sites[0]).await;
    let id = t.draft("REORG", team, rename(team, "A"), &day(4)).await;
    let sent = submitted(&t, &id, &day(4)).await;
    assert_eq!(others(&sent["preflight"]), None, "{sent}");

    let later = t.draft("REORG", team, rename(team, "B"), &day(5)).await;
    submitted(&t, &later, &day(5)).await;
    close(&t, &day(4), &day(4)).await;
    let path = format!("{CHANGES}/{id}");
    let (status, read) = approver(&t).await.call("GET", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{read}");
    let report = &read["preflight"];
    let warned = others(report).unwrap();
    assert_eq!(warned["count"], 1, "{report}");
    assert_eq!(warned["changes"][0]["id"], json!(later), "{report}");
    let all = report["warnings"].as_array().unwrap();
    assert!(
        all.iter().any(|w| w["code"] == "FREEZE_WINDOW_REVIEW"),
        "{report}"
    );
    let passed = report["passed"].as_array().unwrap();
    assert!(!passed.contains(&json!("OTHER_OPEN_CHANGE")), "{report}");
}

/// They apply in the order they were written: the later name stays, and whatever comes after the
/// department is dissolved is not applied and says why.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn changes_to_one_department_due_on_one_day_apply_in_the_order_they_were_written(
    pool: PgPool,
) {
    let t = tenant(pool).await;
    let team = t.dept("Team", t.sites[0]).await;
    let next = t.dept("Next", t.sites[1]).await;
    t.person("One", team, t.workplaces[0], "ACTIVE").await;
    let on = day(4);
    let mut ids = Vec::new();
    let dissolve = json!([
        {"op": "REASSIGN_ORG_UNIT", "fromOrgUnit": team, "toOrgUnit": next, "scope": {"company": "Co"}},
        {"op": "DISSOLVE_ORG_UNIT", "orgUnitId": team}]);
    let go = json!([{"op": "MOVE_ORG_UNIT", "orgUnitId": team, "parentId": t.sites[1]}]);
    for (kind, ops) in [
        ("REORG", rename(team, "A")),
        ("REORG", rename(team, "B")),
        ("REORG", go),
        ("DISSOLVE", dissolve),
        ("REORG", rename(team, "C")),
    ] {
        let (status, sent) = t.change(kind, team, ops, &on).await;
        assert_eq!(status, StatusCode::OK, "{sent}");
        ids.push(sent["id"].as_str().unwrap().to_owned());
    }
    let due = today() + Duration::days(4);
    assert_eq!(apply_due_org_changes(&t.owner, due).await, Ok(4));
    let id = ids.pop().unwrap();
    let last = t.request(&id).await;
    assert_eq!(last["status"], "APPROVED", "{last}");
    assert_eq!(refusals(&last), ["ORG_UNIT_UNAVAILABLE"]);
    // Another day does not help it, and it says so again for that day.
    assert_eq!(redate(&t, &id, &day(5)).await.0, StatusCode::OK);
    let due = due + Duration::days(1);
    assert_eq!(apply_due_org_changes(&t.owner, due).await, Ok(0));
    assert_eq!(refusals(&t.request(&id).await).len(), 2);
    for id in &ids {
        assert_eq!(t.request(id).await["status"], "APPLIED");
    }
    let unit = t.head(team).await.1;
    assert_eq!(
        (&unit["name"], &unit["status"]),
        (&json!("B"), &json!("dissolved"))
    );
}

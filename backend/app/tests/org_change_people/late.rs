// SPDX-License-Identifier: LicenseRef-Proprietary
//! A change whose last approval comes after its date takes effect on the day of that approval,
//! for whoever is in the department then; the days before it keep the department people had.
use console_app::org_change_schedule::apply_due_org_changes;
use console_kernel_core::UserId;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

use super::fixture::{CHANGES, HIRE, Tenant, day, seed, tenant, today};
use super::harness::{Caller, token, user};
use super::hired_today::hired_on;
use super::org_change_fixtures::grant_levels;
use super::person_fixtures::bind_user_to_distinct_person;
use super::redate::redate;

/// A person who decides one step of any change.
pub async fn approver(t: &Tenant) -> Caller {
    let id = user(&t.owner, t.org, "EXECUTIVE").await;
    bind_user_to_distinct_person(&t.owner, id).await;
    grant_levels(&t.owner, id, "org", &["view", "approve"]).await;
    Caller {
        service: t.ops.service.clone(),
        token: Some(token(&t.owner, &t.keys, t.org, id, "EXECUTIVE").await),
    }
}

/// Changes are decided by others, and the drafter is a person of their own.
pub async fn routed(pool: PgPool) -> Tenant {
    let t = tenant(pool).await;
    bind_user_to_distinct_person(&t.owner, UserId::from_uuid(t.actor)).await;
    approver(&t).await;
    t.route_org_changes().await;
    t
}

/// Submits `id`, whose date is then `was`.
pub async fn submitted(t: &Tenant, id: &str, was: &str) -> Value {
    let path = format!("{CHANGES}/{id}/submit");
    let (status, sent) = t.ops.send("POST", &path, Some(json!({})), false).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let sql = format!("UPDATE org_change_requests SET effective_date = '{was}' WHERE id = '{id}'");
    seed(&t.owner, t.org, sql).await;
    sent
}

/// Has every step of the change that was `sent` approved today: what the last approval answers.
pub async fn decided(t: &Tenant, sent: &Value) -> Value {
    let mut last = Value::Null;
    for step in sent["approvalSteps"].as_array().unwrap() {
        let path = format!(
            "{CHANGES}/{}/approval-steps/{}/decision",
            sent["id"].as_str().unwrap(),
            step["id"].as_str().unwrap()
        );
        let body = json!({"decision": "APPROVED"});
        let (status, body) = approver(t)
            .await
            .send("POST", &path, Some(body), false)
            .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        last = body;
    }
    last
}

/// Submits `id`, whose date is then `was`, and has every step approved today.
pub async fn approved(t: &Tenant, id: &str, was: &str) -> Value {
    let sent = submitted(t, id, was).await;
    decided(t, &sent).await
}

/// Closes payroll from `from` to `to`.
pub async fn close(t: &Tenant, from: &str, to: &str) {
    let sql = format!(
        "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
         VALUES ('{}', 'payroll', '{from}', '{to}', 'Closed')",
        t.org
    );
    seed(&t.owner, t.org, sql).await;
}

/// Why the scheduler could not apply it, once for each reason.
pub fn refusals(change: &Value) -> Vec<&str> {
    let events = change["events"].as_array().unwrap().iter();
    let refused = events.filter(|e| e["action"] == "effectuate.refused");
    refused.map(|e| e["reasonCode"].as_str().unwrap()).collect()
}

fn dates(change: &Value) -> Vec<&str> {
    change["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["action"] == "date.passed")
        .map(|e| e["reason"].as_str().unwrap())
        .collect()
}

/// The organisation changes that wait for `who` now: what each asks, and which one.
async fn turn(who: &Caller) -> Vec<Value> {
    let inbox = "/api/v1/me/action-inbox?filter=turn";
    let (status, page) = who.call("GET", inbox, None).await;
    assert_eq!(status, StatusCode::OK, "{page}");
    page["items"].as_array().unwrap().clone()
}

async fn asked(who: &Caller) -> Vec<(String, String)> {
    let text = |v: &Value| v.as_str().unwrap().to_owned();
    let items = turn(who).await;
    let changes = items.iter().map(|i| (text(&i["kind"]), text(&i["id"])));
    let own = changes.filter(|(kind, _)| kind.starts_with("org_change"));
    own.map(|(kind, id)| (kind, id["org_change:".len()..].to_owned()))
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_late_approval_moves_whoever_is_there_that_day_and_leaves_the_days_before(pool: PgPool) {
    let t = routed(pool).await;
    t.apply_from_midnight().await;
    let [there, here] = t.workplaces;
    let team = t.dept("Team", t.sites[1]).await;
    let other = t.dept("Other", t.sites[1]).await;
    let one = t.person("One", team, here, "ACTIVE").await;
    let ops = json!([{"op": "MOVE_ORG_UNIT", "orgUnitId": team, "parentId": t.sites[0]}]);
    let id = t.draft("REORG", team, ops, &day(0)).await;
    // Since its date: one joined, one left, one went to another department.
    let joined = hired_on(&t, team, here, &day(-2)).await;
    let left = t.person("Left", team, here, "EXITED").await;
    let gone = t.person("Gone", other, here, "ACTIVE").await;
    // The days between were paid and closed.
    close(&t, &day(-6), &day(-1)).await;

    let last = approved(&t, &id, &day(-5)).await;
    assert_eq!(apply_due_org_changes(&t.owner, today()).await, Ok(1));
    assert_eq!(last["status"], "APPROVED", "{last}");
    assert_eq!(last["effectiveDate"], json!(day(0)), "{last}");
    assert_eq!(dates(&last), [format!("{}/{}", day(-5), day(0))]);

    let split = |from: &str| {
        vec![
            (from.to_owned(), Some(day(0)), here, "HIRE".to_owned()),
            (day(0), None, there, "TRANSFER".to_owned()),
        ]
    };
    assert_eq!(t.live(one).await, split(HIRE));
    assert_eq!(t.live(joined).await, split(&day(-2)));
    assert_eq!(t.events(one).await[0].2, day(0));
    for kept in [left, gone] {
        assert_eq!(t.live(kept).await.len(), 1);
        assert!(t.events(kept).await.is_empty());
    }
    assert_eq!(t.head(team).await.1["effective_from"], json!(day(0)));
    assert_eq!(t.request(&id).await["status"], "APPLIED");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_in_time_keeps_the_date(pool: PgPool) {
    let t = routed(pool).await;
    let team = t.dept("Team", t.sites[1]).await;
    let ops = json!([{"op": "RENAME_ORG_UNIT", "orgUnitId": team, "name": "New"}]);
    for on in [day(0), day(4)] {
        let id = t.draft("REORG", team, ops.clone(), &on).await;
        let last = approved(&t, &id, &on).await;
        assert_eq!(last["effectiveDate"], json!(on), "{last}");
        assert!(dates(&last).is_empty(), "{last}");
    }
}

/// What happened to a change while it was being approved is told to whoever approves it last, with
/// the date it now has: approved, it could still not take effect.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_last_approval_says_what_keeps_the_change_from_its_date(pool: PgPool) {
    let t = routed(pool).await;
    let mut sent = Vec::new();
    for name in ["Fits", "Hired", "Dissolved", "Closed", "Unread", "Partly"] {
        let team = t.dept(name, t.sites[1]).await;
        t.person(name, team, t.workplaces[1], "ACTIVE").await;
        let ops = json!([{"op": "MOVE_ORG_UNIT", "orgUnitId": team, "parentId": t.sites[0]}]);
        let id = t.draft("REORG", team, ops, &day(0)).await;
        sent.push((team, submitted(&t, &id, &day(-1)).await));
    }
    let found = |last: &Value| {
        assert_eq!(last["effectiveDate"], json!(day(0)), "{last}");
        let blockers = last["preflight"]["blockers"].as_array().unwrap().iter();
        blockers.map(|b| b["code"].clone()).collect::<Vec<_>>()
    };

    let last = decided(&t, &sent[0].1).await;
    assert!(found(&last).is_empty(), "{last}");
    assert_eq!(last["preflight"]["headcount"], 1, "{last}");

    hired_on(&t, sent[1].0, t.workplaces[1], &day(0)).await;
    let last = decided(&t, &sent[1].1).await;
    assert_eq!(found(&last), ["assignment_starts_on_move_date"], "{last}");

    let gone = format!(
        "INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, \
         payload_digest, attributes, receipt) SELECT org_id, org_unit_id, version + 1, \
         gen_random_uuid(), actor_id, payload_digest, attributes || '{{\"status\": \"dissolved\"}}', \
         receipt FROM org_unit_revisions WHERE org_unit_id = '{}'",
        sent[2].0
    );
    seed(&t.owner, t.org, gone).await;
    let last = decided(&t, &sent[2].1).await;
    assert_eq!(found(&last), ["ORG_UNIT_UNAVAILABLE"], "{last}");

    close(&t, &day(0), &day(0)).await;
    let last = decided(&t, &sent[3].1).await;
    assert_eq!(found(&last), ["period_locked"], "{last}");

    // It informs only: where it cannot run, the approval stands and says so, once.
    let partly =
        "jsonb_set(preflight, '{warnings}', '[{\"code\": \"CHECKED_IN_PART\", \"label\": \"\"}]')";
    for (at, submitted) in [(4, "preflight"), (5, partly)] {
        let id = sent[at].1["id"].as_str().unwrap();
        let gone = format!(
            "UPDATE org_change_requests SET target_kind = 'BRANCH', target_ref = 'gone', \
             preflight = {submitted} WHERE id::text = '{id}'"
        );
        seed(&t.owner, t.org, gone).await;
        let last = decided(&t, &sent[at].1).await;
        assert_eq!(last["status"], "APPROVED", "{last}");
        let told = last["preflight"]["warnings"].as_array().unwrap().iter();
        let told: Vec<_> = told.map(|w| w["code"].as_str().unwrap()).collect();
        assert_eq!(told, ["CHECKED_IN_PART"], "{last}");
    }
}

/// Both take effect on the day of their last approval, the one written first first. Whoever the
/// first one moved cannot move again that day: the second waits, says so, and applies on the next.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_late_changes_to_one_department_apply_on_one_day_unless_they_move_the_same_people(
    pool: PgPool,
) {
    let t = routed(pool).await;
    t.apply_from_midnight().await;
    let [there, here] = t.workplaces;
    let team = t.dept("Team", t.sites[1]).await;
    let one = t.person("One", team, here, "ACTIVE").await;
    let rename = json!([{"op": "RENAME_ORG_UNIT", "orgUnitId": team, "name": "New"}]);
    let renamed = t.draft("REORG", team, rename, &day(0)).await;
    let go = json!([{"op": "MOVE_ORG_UNIT", "orgUnitId": team, "parentId": t.sites[0]}]);
    let went = t.draft("REORG", team, go, &day(0)).await;
    let back = json!([{"op": "MOVE_ORG_UNIT", "orgUnitId": team, "parentId": t.sites[1]}]);
    let came = t.draft("REORG", team, back, &day(0)).await;
    approved(&t, &came, &day(-1)).await;
    approved(&t, &went, &day(-3)).await;
    approved(&t, &renamed, &day(-2)).await;

    assert_eq!(apply_due_org_changes(&t.owner, today()).await, Ok(2));
    assert_eq!(t.request(&renamed).await["status"], "APPLIED");
    assert_eq!(t.request(&went).await["status"], "APPLIED");
    let waits = t.request(&came).await;
    assert_eq!(waits["status"], "APPROVED", "{waits}");
    assert_eq!(refusals(&waits), ["ASSIGNMENT_STARTS_ON_MOVE_DATE"]);
    // The list says so too, and only of the change that failed.
    let (_, list) = t.ops.send("GET", CHANGES, None, false).await;
    let failed = list["items"].as_array().unwrap().iter();
    let failed: Vec<_> = failed.filter(|c| c["refused"] == true).collect();
    assert_eq!((failed.len(), &failed[0]["id"]), (1, &json!(came)));
    // It waits for whoever may move it, its writer or not, until somebody has.
    let other = t.caller("SUPER_ADMIN").await;
    let waiting = [("org_change_apply".to_owned(), came.clone())];
    assert_eq!(asked(&t.ops).await, waiting);
    assert_eq!(asked(&other).await, waiting);
    // The task says that it failed and on what, instead of that it waits.
    let tasks = turn(&other).await;
    let task = tasks.iter().find(|i| i["kind"] == "org_change_apply");
    let task = task.unwrap();
    let why = json!({"reason_code": "ASSIGNMENT_STARTS_ON_MOVE_DATE"});
    assert_eq!(task["context"]["refused"], why, "{task}");

    let (status, moved) = redate(&t, &came, &day(1)).await;
    assert_eq!(status, StatusCode::OK, "{moved}");
    assert_eq!(moved.get("refused"), None);
    assert!(asked(&other).await.is_empty());
    let tomorrow = today() + Duration::days(1);
    assert_eq!(apply_due_org_changes(&t.owner, tomorrow).await, Ok(1));
    let placed: Vec<_> = t.live(one).await.into_iter().map(|p| (p.0, p.2)).collect();
    let expected = [(HIRE.to_owned(), here), (day(0), there), (day(1), here)];
    assert_eq!(placed, expected);
    assert_eq!(t.head(team).await.1["name"], "New");
}

/// The check of a draft whose own date has passed reads the day it can take effect on.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_draft_sent_after_its_date_is_checked_and_applied_for_today(pool: PgPool) {
    let t = tenant(pool).await;
    let [there, here] = t.workplaces;
    let team = t.dept("Team", t.sites[1]).await;
    let one = t.person("One", team, here, "ACTIVE").await;
    let joined: Uuid = hired_on(&t, team, here, &day(-2)).await;
    let ops = json!([{"op": "MOVE_ORG_UNIT", "orgUnitId": team, "parentId": t.sites[0]}]);
    let id = t.draft("REORG", team, ops, &day(0)).await;
    let sql = format!(
        "UPDATE org_change_requests SET effective_date = '{}' WHERE id = '{id}'",
        day(-5)
    );
    seed(&t.owner, t.org, sql).await;
    close(&t, &day(-6), &day(-1)).await;

    let path = format!("{CHANGES}/{id}/preflight");
    let (_, checked) = t.ops.call("POST", &path, None).await;
    let report = &checked["preflight"];
    assert_eq!(report["blockers"], json!([]), "{report}");
    assert_eq!(report["warnings"], json!([]), "{report}");
    let body = json!({"receipt": report["receipt"]});
    let path = format!("{CHANGES}/{id}/submit");
    let (status, sent) = t.ops.send("POST", &path, Some(body), false).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    assert_eq!(sent["status"], "APPLIED", "{sent}");
    assert_eq!(sent["effectiveDate"], json!(day(0)), "{sent}");
    assert_eq!(dates(&sent), [format!("{}/{}", day(-5), day(0))]);
    for who in [one, joined] {
        let now = t.live(who).await;
        assert_eq!((now[1].0.as_str(), now[1].2), (day(0).as_str(), there));
    }
}

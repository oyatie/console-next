// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a check says a change alters besides its own ops, and what the drafter confirms.
use super::fixture::{CHANGES, Tenant, code, day, seed, tenant};
use super::harness::user;
use super::org_change_fixtures::grant_levels;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

async fn check(t: &Tenant, id: &str) -> Value {
    let path = format!("{CHANGES}/{id}/preflight");
    let (status, body) = t.ops.call("POST", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["preflight"].clone()
}

fn effect(report: &Value, code: &str) -> Option<i64> {
    report["effects"]
        .as_array()?
        .iter()
        .find(|e| e["code"] == code)
        .and_then(|e| e["count"].as_i64())
}

/// A grant of another account on `scope` (kind, column, node).
async fn grant(t: &Tenant, (kind, column, node): (&str, &str, Uuid)) {
    let holder = user(&t.owner, t.org, "MEMBER").await;
    grant_levels(&t.owner, holder, "hr_basic", &["view"]).await;
    let sql = format!(
        "UPDATE access_grants SET scope_kind = '{kind}', {column} = '{node}' WHERE account_id = '{}'",
        holder.as_uuid()
    );
    seed(&t.owner, t.org, sql).await;
}

async fn insured(t: &Tenant, workplace: Uuid, version: i32, main: Option<Uuid>) {
    let (org, actor) = (t.org, t.actor);
    let (mode, main) = main.map_or(("OWN", "NULL".to_owned()), |m| {
        ("PART_OF", format!("'{m}'"))
    });
    let sql = format!(
        "INSERT INTO workplace_insurance_revisions (org_id, workplace_id, insurer, version, command_id, \
         effective_from, status, unit_mode, main_workplace_id, change_mode, reason_code, actor_id, \
         payload_digest, settings_snapshot) SELECT '{org}', '{workplace}', i, {version}, gen_random_uuid(), \
         '2026-01-01', 'ESTABLISHED_NUMBER_PENDING', '{mode}', {main}, 'GOVERNED', 'TEST', '{actor}', \
         decode(repeat('ab', 32), 'hex'), '{{}}' FROM unnest(ARRAY['NPS', 'NHIS', 'EI', 'IACI']) i"
    );
    seed(&t.owner, org, sql).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_move_says_what_follows_from_the_new_place(pool: PgPool) {
    let t = tenant(pool).await;
    let team = t.dept("Team", t.sites[0]).await;
    t.person("One", team, t.workplaces[0], "ACTIVE").await;
    t.person("Two", team, t.workplaces[0], "ON_LEAVE").await;
    let ops = json!([{"op": "MOVE_ORG_UNIT", "orgUnitId": team, "parentId": t.sites[1]}]);
    let id = t.draft("REORG", team, ops, &day(2)).await;

    // Nothing is recorded about schedules or insurance, so nothing is said about them.
    let report = check(&t, &id).await;
    assert_eq!(
        report["effects"],
        json!([{"code": "ACCESS_SCOPE", "count": 0}])
    );
    assert!(
        report["passed"]
            .as_array()
            .unwrap()
            .contains(&json!("CHANGE_REHEARSED"))
    );

    // The grant on the old workplace loses the team; the one on the team follows it.
    grant(&t, ("WORKPLACE", "workplace_id", t.workplaces[0])).await;
    grant(&t, ("DEPARTMENT", "org_unit_id", team)).await;
    // The new workplace has its own schedule and is insured through the old one.
    let (org, actor, there) = (t.org, t.actor, t.workplaces[1]);
    let sql = format!(
        "WITH p AS (INSERT INTO attendance_work_patterns (org_id, name, kind, spec, weekly_minutes, cycle_days, \
         created_by, idempotency_key, request_fingerprint) VALUES ('{org}', 'Two shifts', 'WEEKLY', '{{}}', 2400, 7, \
         '{actor}', repeat('p', 32), repeat('a', 64)) RETURNING id) \
         INSERT INTO attendance_schedule_layers (org_id, scope_kind, workplace_id, pattern_id, effective_from, version, \
         created_by, idempotency_key, request_fingerprint) SELECT '{org}', 'WORKPLACE', '{there}', p.id, '2026-01-01', 1, \
         '{actor}', repeat('l', 32), repeat('a', 64) FROM p"
    );
    seed(&t.owner, org, sql).await;
    insured(&t, t.workplaces[0], 1, None).await;
    insured(&t, there, 1, Some(t.workplaces[0])).await;
    let report = check(&t, &id).await;
    assert_eq!(effect(&report, "ACCESS_SCOPE"), Some(1), "{report}");
    assert_eq!(effect(&report, "WORK_SCHEDULE"), Some(2), "{report}");
    assert_eq!(effect(&report, "INSURANCE_WORKPLACE"), Some(0), "{report}");

    // A corrected number changes no unit: the people there are still insured through the old one.
    let number = json!({
        "expected_version": 1, "effective_from": "2026-01-01", "reason_code": "INSURANCE_NUMBER",
        "insurers": [{ "insurer": "EI", "status": "ESTABLISHED", "mgmt_no": "12345678901",
                       "established_on": "2026-01-01" }],
    });
    let path = format!("/api/v1/workplaces/{there}/insurance");
    let (status, saved) = t.ops.call("PUT", &path, Some(number)).await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let report = check(&t, &id).await;
    assert_eq!(effect(&report, "INSURANCE_WORKPLACE"), Some(0), "{report}");

    insured(&t, there, 3, None).await;
    let report = check(&t, &id).await;
    assert_eq!(effect(&report, "INSURANCE_WORKPLACE"), Some(2), "{report}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn access_that_ends_is_confirmed_with_the_submission_and_kept_with_it(pool: PgPool) {
    let t = tenant(pool).await;
    let team = t.dept("Team", t.sites[0]).await;
    grant(&t, ("DEPARTMENT", "org_unit_id", team)).await;
    let ops = json!([{"op": "DISSOLVE_ORG_UNIT", "orgUnitId": team}]);
    let id = t.draft("DISSOLVE", team, ops, &day(2)).await;
    let submit = format!("{CHANGES}/{id}/submit");

    let report = check(&t, &id).await;
    let warning = report["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|w| w["code"] == "ACCESS_ENDS")
        .unwrap();
    assert_eq!(
        (&warning["count"], &warning["acknowledge"]),
        (&json!(1), &json!(true))
    );

    let mut body = json!({"receipt": report["receipt"]});
    let (status, refused) = t.ops.send("POST", &submit, Some(body.clone()), false).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(code(&refused), "org_change.refuse.warning_unacknowledged");

    // Access given on the department after the check was read is shown before anything is sent.
    grant(&t, ("DEPARTMENT", "org_unit_id", team)).await;
    body["acknowledged"] = json!(["ACCESS_ENDS"]);
    let (status, refused) = t.ops.send("POST", &submit, Some(body), false).await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(code(&refused), "org_change.refuse.check_changed");
    assert_eq!(t.request(&id).await["status"], "DRAFT");

    let body = json!({"receipt": check(&t, &id).await["receipt"], "acknowledged": ["ACCESS_ENDS"]});
    let (status, sent) = t.ops.send("POST", &submit, Some(body), false).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let kept = t.request(&id).await["preflight"].clone();
    assert_eq!(kept["acknowledged"], json!(["ACCESS_ENDS"]));
    assert_eq!(kept.get("receipt"), None);
}

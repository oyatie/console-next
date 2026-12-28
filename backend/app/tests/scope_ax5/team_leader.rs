// SPDX-License-Identifier: LicenseRef-Proprietary
//! A team leader holds attendance for one department and nothing else. It reaches the hours of the
//! people placed there on each day, their own day excepted, and opens neither the staff card, pay,
//! the bank account nor another team.
use super::support::{Ctx, add_user, ctx};
use super::world::{World, world};
use super::{FORBIDDEN, code};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

const ENTRIES: &str = "/api/v1/attendance/entries";

struct Team {
    w: World,
    /// In the leader's department until the day before `moved_on`.
    mover: String,
    member: String,
    /// The leader's own employee record, in the same department.
    own: String,
    /// In the other department of the same workplace.
    other: String,
    before: String,
    moved_on: String,
}

async fn fixture(pool: &PgPool, sql: String) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

async fn team(pool: PgPool) -> Team {
    let w = world(pool).await;
    let site = Some((w.le_a.as_str(), w.wp_a.as_str()));
    let member = w.person("T-001", &w.branch_a, &w.dept_x, site).await;
    let own = w.person("T-002", &w.branch_a, &w.dept_x, site).await;
    let other = w.person("T-003", &w.branch_a, &w.dept_y, site).await;
    let mover = w.a1.clone();
    let mut sql = String::new();
    for id in [&mover, &member, &own, &other, &w.b1] {
        sql.push_str(&format!(
            "UPDATE employees SET hire_on = entity_today() - 60 WHERE id = '{id}';
             UPDATE employment_assignments SET valid_from = entity_today() - 60 WHERE employee_id = '{id}';
             UPDATE employee_lifecycle_events SET effective_date = entity_today() - 60
              WHERE employee_id = '{id}' AND event_type = 'ONBOARD';"
        ));
    }
    sql.push_str(&format!(
        "UPDATE employees SET org_unit_id = '{to}' WHERE id = '{mover}';
         INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, to_status, from_org_unit_id,
                to_org_unit_id, effective_date, comment, created_by, state)
         VALUES ('{org}', '{mover}', 'TRANSFER', 'ACTIVE', '{from}', '{to}', entity_today() - 2, 'move', '{ops}', 'APPLIED');",
        org = w.org, from = w.dept_x, to = w.dept_y, ops = w.ops.user.as_uuid(),
    ));
    fixture(&w.pool, sql).await;
    let (before, moved_on) =
        sqlx::query_as("SELECT (entity_today() - 3)::text, (entity_today() - 2)::text")
            .fetch_one(&w.pool)
            .await
            .unwrap();
    Team {
        w,
        mover,
        member,
        own,
        other,
        before,
        moved_on,
    }
}

impl Team {
    /// An account of the leader's own record holding attendance at `levels` for their department.
    async fn leader(&mut self, levels: &[&str]) -> Ctx {
        let user = add_user(&self.w.pool, self.w.org, &[]).await;
        fixture(
            &self.w.pool,
            format!(
                "UPDATE users SET employee_id = NULL WHERE employee_id = '{own}';
                 UPDATE users SET employee_id = '{own}' WHERE id = '{user}';",
                own = self.own,
                user = user.as_uuid(),
            ),
        )
        .await;
        let lines = json!([{ "domain": "attendance", "levels": levels }]);
        let role = self.w.role(&format!("Leader {levels:?}"), lines).await;
        let unit = self.w.dept_x.clone();
        self.w.grant(user, &role, "DEPARTMENT", Some(&unit)).await;
        ctx(&self.w.pool, self.w.org, user, &[], None).await
    }
}

fn typed(person: &str, date: &str) -> Value {
    json!({ "cells": [{ "employee_id": person, "work_date": date, "value": "9-20" }],
            "source": "MANUAL", "evidence": { "kind": "PAPER_SHEET" } })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leader_corrects_the_hours_of_their_team_on_its_days(pool: PgPool) {
    let mut t = team(pool).await;
    let leader = t.leader(&["edit"]).await;
    for (person, date, allowed) in [
        (&t.member, &t.before, true),
        (&t.mover, &t.before, true),
        (&t.mover, &t.moved_on, false),
        (&t.other, &t.before, false),
        (&t.w.b1, &t.before, false),
    ] {
        let preview = json!({ "cells": typed(person, date)["cells"] });
        let (status, body) = leader
            .call("POST", &format!("{ENTRIES}/preview"), Some(preview))
            .await;
        // A day out of range is a refused square, as a day somebody was not there.
        assert_eq!(status, StatusCode::OK, "{date}: {body}");
        assert_eq!(body["ok"], i64::from(allowed), "{date}: {body}");
        let (status, body) = leader
            .call("POST", ENTRIES, Some(typed(person, date)))
            .await;
        if allowed {
            assert_eq!(status, StatusCode::CREATED, "{date}: {body}");
        } else {
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{date}: {body}");
            let refused = &body["error"]["details"]["refused"][0];
            assert_eq!(refused["code"], "not_on_roster", "{date}: {body}");
        }
    }
    let (status, body) = leader
        .call("POST", ENTRIES, Some(typed(&t.own, &t.before)))
        .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    assert_eq!(body["error"]["details"]["refused"][0]["code"], "own_row");

    // A correction, a removal and the undo of a batch follow the same range.
    let (status, theirs) =
        t.w.ops
            .call("POST", ENTRIES, Some(typed(&t.other, &t.before)))
            .await;
    assert_eq!(status, StatusCode::CREATED, "{theirs}");
    let entries: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT id, batch_id FROM attendance_entries WHERE employee_id = ANY($1::uuid[]) ORDER BY employee_id = $2::uuid",
    )
    .bind([&t.member, &t.other].map(|id| Uuid::parse_str(id).unwrap()))
    .bind(Uuid::parse_str(&t.other).unwrap())
    .fetch_all(&t.w.pool)
    .await
    .unwrap();
    assert_eq!(entries.len(), 2);
    let evidence = json!({ "kind": "PAPER_SHEET" });
    for ((entry, batch), allowed) in entries.into_iter().zip([true, false]) {
        let (status, body) = leader
            .call(
                "POST",
                &format!("{ENTRIES}/{entry}/correct"),
                Some(json!({ "value": "9-19", "reason": "Signed sheet", "evidence": evidence })),
            )
            .await;
        let expected = if allowed {
            StatusCode::CREATED
        } else {
            FORBIDDEN
        };
        assert_eq!(status, expected, "{body}");
        let undo = format!("/api/v1/attendance/batches/{batch}/undo");
        let (status, body) = leader
            .call("POST", &undo, Some(json!({ "reason": "Typed twice" })))
            .await;
        let expected = if allowed { StatusCode::OK } else { FORBIDDEN };
        assert_eq!(status, expected, "{body}");
    }

    // What the office recorded of the leader stands, and so does a day before somebody was hired.
    for (person, refusal) in [
        (&t.own, (StatusCode::UNPROCESSABLE_ENTITY, "own_row")),
        (&t.member, (FORBIDDEN, "forbidden")),
    ] {
        let (status, saved) =
            t.w.ops
                .call("POST", ENTRIES, Some(typed(person, &t.moved_on)))
                .await;
        assert_eq!(status, StatusCode::CREATED, "{saved}");
        if *person == t.member {
            let hired =
                format!("UPDATE employees SET hire_on = entity_today() WHERE id = '{person}'");
            fixture(&t.w.pool, hired).await;
        }
        let undo = format!(
            "/api/v1/attendance/batches/{}/undo",
            saved["batch_id"].as_str().unwrap()
        );
        let why = json!({ "reason": "Typed twice" });
        let (status, body) = leader.call("POST", &undo, Some(why.clone())).await;
        assert_eq!((status, code(&body)), refusal, "{body}");
        let (status, body) = t.w.ops.call("POST", &undo, Some(why)).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }

    // Who may only look changes nothing.
    let reader = t.leader(&["view"]).await;
    let (status, body) = reader
        .call("POST", ENTRIES, Some(typed(&t.member, &t.moved_on)))
        .await;
    assert_eq!(status, FORBIDDEN, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leader_decides_overtime_of_their_team_alone(pool: PgPool) {
    let mut t = team(pool).await;
    let leader = t.leader(&["approve"]).await;
    let plan = json!({ "action": "PRIOR_APPROVED", "work_date": "2099-03-16", "from_minutes": 1080,
                       "to_minutes": 1200, "reason": "Stock count" });
    for (person, allowed) in [
        (&t.member, true),
        (&t.own, false),
        (&t.other, false),
        (&t.mover, false),
        (&t.w.b1, false),
    ] {
        let path = format!("/api/v1/attendance/people/{person}/overtime-decisions");
        let (status, body) = leader.call("POST", &path, Some(plan.clone())).await;
        let expected = if allowed {
            StatusCode::CREATED
        } else {
            FORBIDDEN
        };
        assert_eq!(status, expected, "{body}");
    }
    // The leader of the other department has the person who moved there.
    let read = |date: &str| {
        format!(
            "/api/v1/attendance/people/{}/overtime-decisions?work_date={date}",
            t.mover
        )
    };
    for (date, expected) in [(&t.before, StatusCode::OK), (&t.moved_on, FORBIDDEN)] {
        let (status, body) = leader.call("GET", &read(date), None).await;
        assert_eq!(status, expected, "{date}: {body}");
    }
    // Deciding is not typing: that is a level of its own.
    let (status, body) = leader
        .call("POST", ENTRIES, Some(typed(&t.member, &t.before)))
        .await;
    assert_eq!(status, FORBIDDEN, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn reading_attendance_opens_the_hours_of_the_range_and_no_other_record(pool: PgPool) {
    let mut t = team(pool).await;
    let month = t.before[..7].to_owned();
    let leader = t.leader(&["view", "edit", "approve"]).await;
    let position = "UPDATE employees SET position = 'Shift lead' WHERE id = ";
    fixture(&t.w.pool, format!("{position}'{}'", t.member)).await;
    let mut seen = Vec::new();
    for path in [
        format!("/api/v1/attendance/month?month={month}"),
        format!("/api/v1/attendance/days?date={}&rows=all", t.before),
        format!("/api/v1/attendance/people/{}/month?month={month}", t.member),
    ] {
        let (status, body) = leader.call("GET", &path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        let text = body.to_string();
        assert!(text.contains(&t.member), "{path}");
        for hidden in [&t.other, &t.w.b1, &t.w.a2] {
            assert!(!text.contains(hidden), "{path}: {body}");
        }
        // The phone number, the pay every fixture person has, and a position.
        for secret in ["010-1234-0000", "01012340000", "3000000", "Shift lead"] {
            assert!(!text.contains(secret), "{path}: {body}");
        }
        seen.push(body);
    }
    // Whoever reads the staff records reads the position with the hours.
    let path = format!("/api/v1/attendance/month?month={month}");
    let (status, body) = t.w.ops.call("GET", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(body.to_string().contains("Shift lead"), "{body}");
    // Somebody who moved out is there for the days they spent in the department, and none after.
    assert_eq!(seen[0]["people_total"], 3, "{}", seen[0]);
    let rows = seen[0]["rows"].as_array().unwrap();
    let mover = rows.iter().find(|r| r["employee_id"] == t.mover).unwrap();
    let last = mover["cells"].as_array().unwrap().last().unwrap();
    assert_eq!(last["date"], t.before, "{mover}");
    let path = format!("/api/v1/attendance/people/{}/month?month={month}", t.other);
    let (status, body) = leader.call("GET", &path, None).await;
    assert_eq!(status, FORBIDDEN, "{body}");

    for path in [
        "/api/v1/employees?limit=100".to_owned(),
        format!("/api/v1/employees/{}", t.member),
        format!("/api/v1/employees/{}/lifecycle-events", t.member),
        format!("/api/v1/employees/{}/personal-facts", t.member),
        format!("/api/v1/employees/{}/bank-account", t.member),
        format!("/api/v1/employees/{}/contracts", t.member),
        "/api/v1/payroll/runs".to_owned(),
        "/api/v1/payroll/pay-groups".to_owned(),
    ] {
        let (status, body) = leader.call("GET", &path, None).await;
        assert_eq!(status, FORBIDDEN, "{path}: {} {body}", code(&body));
        // The refusal is the leader's, not the path's.
        let (status, body) = t.w.ops.call("GET", &path, None).await;
        assert_ne!(status, FORBIDDEN, "{path}: {body}");
        assert_ne!(status, StatusCode::METHOD_NOT_ALLOWED, "{path}");
    }
}

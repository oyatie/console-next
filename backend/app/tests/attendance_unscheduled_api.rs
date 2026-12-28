// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
//! The assembled REST router forwards the no-schedule filter and preserves scope counts.

use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

#[path = "support/places.rs"]
mod places;
#[path = "support/http.rs"]
mod support;
use support::{ctx, employee_body, structure, tenant};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn day_board_rest_filters_a_mixed_group_only_when_requested(pool: PgPool) {
    let (org, owner) = tenant(&pool, &["SUPER_ADMIN"]).await;
    let admin = ctx(&pool, org, owner, &["SUPER_ADMIN"], None).await;
    let (entity, workplace, branch, unit) = structure(&admin).await;
    let mut people = Vec::new();
    for number in ["UNSCHEDULED", "SCHEDULED"] {
        let mut body = employee_body(number, &branch, &unit);
        body["hire_date"] = json!("2026-01-02");
        let (status, hired) = admin.call("POST", "/api/v1/employees", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{hired}");
        let person = hired["employee"]["id"].as_str().unwrap().to_owned();
        let (status, bound) = admin.call("POST", "/api/v1/employment-assignments", Some(json!({"employee_id": person, "legal_entity_id": entity, "workplace_id": workplace, "valid_from": "2026-01-02"}))).await;
        assert_eq!(status, StatusCode::CREATED, "{bound}");
        people.push(person);
    }
    let work = json!({"kind": "WORK", "shift": {"start": 540, "end": 1080, "breaks": [{"start": 720, "end": 780}]}});
    let (status, pattern) = admin.call("POST", "/api/v1/attendance/patterns", Some(json!({"name": "Office", "kind": "WEEKLY", "days": [work, work, work, work, work, {"kind": "REST_DAY"}, {"kind": "WEEKLY_HOLIDAY"}]}))).await;
    assert_eq!(status, StatusCode::CREATED, "{pattern}");
    let (status, assigned) = admin.call("POST", "/api/v1/attendance/schedule/layers", Some(json!({"targets": [{"scope_kind": "PERSON", "scope_id": people[1]}], "pattern_id": pattern["id"], "effective_from": "2026-01-02", "reason": "STANDARD"}))).await;
    assert!(status.is_success(), "{assigned}");

    for query in ["", "&no_schedule_only=false", "&no_schedule_only=true"] {
        let (status, board) = admin
            .call(
                "GET",
                &format!("/api/v1/attendance/days?date=2026-10-06{query}"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{board}");
        assert_eq!(board["ledger"]["people"], 2);
        assert_eq!(board["ledger"]["no_schedule"], 1);
        let groups = board["groups"].as_array().unwrap();
        assert_eq!(groups.len(), 1);
        let rows = groups[0]["rows"].as_array().unwrap();
        if query.ends_with("true") {
            assert_eq!(
                rows.len(),
                1,
                "REST no_schedule_only must exclude scheduled people"
            );
            assert_eq!(rows[0]["employee_id"], people[0]);
            assert_eq!(rows[0]["day"]["plan"]["kind"], "NO_SCHEDULE");
            assert_eq!(groups[0]["hidden"], 0);
        } else {
            assert_eq!(
                rows.len(),
                2,
                "omitted or false must retain both issue rows"
            );
        }
    }

    let (status, filtered) = admin
        .call(
            "GET",
            "/api/v1/attendance/days?date=2026-10-06&mark=NO_RECORD&limit=1",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{filtered}");
    assert_eq!(filtered["ledger"]["people"], 2);
    assert_eq!(
        filtered["issue_groups"],
        json!([
            {"kind": "NO_RECORD", "count": 1, "earliest_date": "2026-10-01"},
            {"kind": "NO_SCHEDULE", "count": 1, "earliest_date": "2026-10-01"}
        ])
    );
    assert_eq!(filtered["groups"][0]["rows"].as_array().unwrap().len(), 1);
    assert_eq!(filtered["groups"][0]["rows"][0]["employee_id"], people[1]);
    let (status, empty) = admin
        .call(
            "GET",
            "/api/v1/attendance/days?date=2026-10-06&mark=MISSING_OUT",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{empty}");
    assert_eq!(empty["groups"], json!([]));
    assert_eq!(empty["issue_groups"], filtered["issue_groups"]);
    let (status, invalid) = admin
        .call(
            "GET",
            "/api/v1/attendance/days?date=2026-10-06&mark=UNKNOWN",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}");
    assert_eq!(invalid["error"]["code"], "invalid_query");
    for path in [
        "/api/v1/attendance/days?date=2026-10-06&limit=0",
        "/api/v1/attendance/days?date=2026-10-06&limit=201",
        "/api/v1/attendance/month?month=2026-10&limit=0",
        "/api/v1/attendance/month?month=2026-10&limit=201",
    ] {
        let (status, invalid) = admin.call("GET", path, None).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{path}: {invalid}");
        assert_eq!(invalid["error"]["code"], "invalid_query");
    }

    let (status, saved) = admin
        .call(
            "POST",
            "/api/v1/attendance/entries",
            Some(json!({
                "cells": [{"employee_id": people[1], "work_date": "2026-10-06", "value": "="}],
                "source": "MANUAL", "evidence": {"kind": "PAPER_SHEET"}
            })),
        )
        .await;
    assert!(status.is_success(), "{saved}");
    let (status, board) = admin
        .call(
            "GET",
            "/api/v1/attendance/days?date=2026-10-06&rows=all",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{board}");
    let day = board["groups"][0]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["employee_id"] == people[1])
        .unwrap()["day"]
        .clone();
    assert_eq!(
        day["intervals"],
        json!([
            {"start": 540, "end": 720, "minutes": 180, "category": "WORK", "recognised": true, "reason_code": "SCHEDULED_WORK", "rule_version": "ATTENDANCE_RECOGNITION_V1"},
            {"start": 720, "end": 780, "minutes": 60, "category": "BREAK", "recognised": false, "reason_code": "SCHEDULED_BREAK", "rule_version": "ATTENDANCE_RECOGNITION_V1"},
            {"start": 780, "end": 1080, "minutes": 300, "category": "WORK", "recognised": true, "reason_code": "SCHEDULED_WORK", "rule_version": "ATTENDANCE_RECOGNITION_V1"}
        ])
    );
    let (status, person_month) = admin
        .call(
            "GET",
            &format!(
                "/api/v1/attendance/people/{}/month?month=2026-10",
                people[1]
            ),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{person_month}");
    assert_eq!(
        person_month["days"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["date"] == "2026-10-06")
            .unwrap()["intervals"],
        day["intervals"]
    );
    for (query, expected_rows, expected_hidden) in [
        ("", 1, 1),
        ("&rows=all", 2, 0),
        ("&rows=all&no_schedule_only=true", 1, 0),
        ("&rows=all&issues_only=true", 1, 1),
        ("&mark=NO_SCHEDULE", 1, 0),
    ] {
        let (status, board) = admin
            .call(
                "GET",
                &format!("/api/v1/attendance/days?date=2026-10-06{query}"),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{board}");
        assert_eq!(board["ledger"]["people"], 2);
        let group = &board["groups"][0];
        assert_eq!(group["rows"].as_array().unwrap().len(), expected_rows);
        assert_eq!(group["hidden"], expected_hidden);
    }
    let (status, _) = admin
        .call(
            "GET",
            "/api/v1/attendance/days?date=2026-10-06&rows=invalid",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    // A department grant reads the days its people spent in it: one of the two moved there on
    // the 6th, and the colleague beside them stays out of every row and count.
    let reader =
        console_platform_test_support::seed_active_user(&pool, org, "MEMBER", "Scoped reader")
            .await;
    let role = uuid::Uuid::new_v4();
    let mut departments = Vec::new();
    for name in ["People team", "Sibling team"] {
        let body = json!({"kind": "DEPARTMENT", "name": name, "workplace_id": workplace});
        let (status, made) = admin
            .call("POST", "/api/v1/org-structure/units", Some(body))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{made}");
        departments.push(made["id"].as_str().unwrap().to_owned());
    }
    let [department, sibling] = [&departments[0], &departments[1]];
    for (person, unit) in [(&people[1], department), (&people[0], sibling)] {
        let (status, moved) = admin
            .call(
                "POST",
                &format!("/api/v1/employees/{person}/lifecycle-events"),
                Some(json!({"event_type": "TRANSFER", "to_org_unit_id": unit,
                            "effective_date": "2026-10-06", "comment": "synthetic"})),
            )
            .await;
        assert_eq!(status, StatusCode::OK, "{moved}");
    }
    sqlx::query("INSERT INTO access_roles (org_id,id,name_ko,status,version,created_by) VALUES ($1,$2,'조회','ACTIVE',1,$3)")
        .bind(org).bind(role).bind(owner.as_uuid()).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO access_role_versions (org_id,role_id,version,name_ko,status,change_mode,created_by) VALUES ($1,$2,1,'조회','ACTIVE','SETUP',$3)")
        .bind(org).bind(role).bind(owner.as_uuid()).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) VALUES ($1,$2,1,'hr_basic',ARRAY['view'])")
        .bind(org).bind(role).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,org_unit_id,valid_from,effective_in_setup,change_mode,reason_code,granted_by) VALUES ($1,$2,$3,'DEPARTMENT',$4,now()-interval '1 day',true,'SETUP','TEST',$5)")
        .bind(org).bind(reader.as_uuid()).bind(role).bind(uuid::Uuid::parse_str(department).unwrap()).bind(owner.as_uuid()).execute(&pool).await.unwrap();
    let scoped = ctx(&pool, org, reader, &["MEMBER"], None).await;
    let (_, foreign, foreigner) = places::other_tenant(&pool).await;
    let (plant, plant_unit, planted) = places::other_workplace(&pool, &admin, &entity).await;
    for (day, count) in [("2026-10-05", 0), ("2026-10-06", 1)] {
        let path = format!("/api/v1/attendance/days?date={day}&rows=all");
        let (status, board) = scoped.call("GET", &path, None).await;
        assert_eq!(status, StatusCode::OK, "{board}");
        assert_eq!(board["ledger"]["people"], count);
        assert_eq!(board["ledger"]["no_schedule"], 0);
        assert_eq!(board["issue_groups"], json!([]));
        assert!(!board.to_string().contains(&people[0]), "{board}");
    }
    let (status, month) = scoped
        .call("GET", "/api/v1/attendance/month?month=2026-10", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{month}");
    assert_eq!(month["people_total"], 1);
    assert_eq!(month["rows"][0]["employee_id"], people[1]);
    assert_eq!(month["rows"][0]["cells"][0]["date"], "2026-10-06");
    assert!(!month.to_string().contains(&people[0]), "{month}");
    let person = |id: &str, month: &str| format!("/people/{id}/month?month={month}");
    let unit_day = |unit: &str| format!("/days?date=2026-10-06&unit_id={unit}");
    let (status, own) = scoped
        .call(
            "GET",
            &format!("/api/v1/attendance{}", person(&people[1], "2026-11")),
            None,
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{own}");
    // A month they spent partly elsewhere has the days since they came.
    let path = format!("/api/v1/attendance{}", person(&people[1], "2026-10"));
    let (status, partly) = scoped.call("GET", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{partly}");
    let days = partly["days"].as_array().unwrap();
    assert_eq!((days.len(), &days[0]["date"]), (26, &json!("2026-10-06")));
    // Refused: the sibling department and another workplace.
    // Another tenant's person and unit answer as ones that do not exist.
    let this_month = &support::today_kst()[..7];
    for (path, expected) in [
        (person(&people[0], "2026-11"), StatusCode::FORBIDDEN),
        (person(&planted, this_month), StatusCode::FORBIDDEN),
        (person(&foreigner, this_month), StatusCode::NOT_FOUND),
        (unit_day(sibling), StatusCode::FORBIDDEN),
        (unit_day(&unit), StatusCode::FORBIDDEN),
        (unit_day(&plant_unit), StatusCode::FORBIDDEN),
        (unit_day(&foreign), StatusCode::NOT_FOUND),
        (
            format!("/month?month=2026-10&workplace_id={plant}"),
            StatusCode::FORBIDDEN,
        ),
        ("/schedule/tree".to_owned(), StatusCode::FORBIDDEN),
    ] {
        let path = format!("/api/v1/attendance{path}");
        let (status, denied) = scoped.call("GET", &path, None).await;
        assert_eq!(status, expected, "{path}: {denied}");
        for shown in ["days", "rows", "ledger", "issue_groups"] {
            assert!(denied.get(shown).is_none(), "{path}: {denied}");
        }
    }
    sqlx::query("UPDATE access_grants SET status='REVOKED',revoked_at=now(),revoked_by=$2 WHERE org_id=$1 AND account_id=$2")
        .bind(org).bind(reader.as_uuid()).execute(&pool).await.unwrap();
    let (status, denied) = scoped
        .call("GET", "/api/v1/attendance/days?date=2026-10-06", None)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert!(denied.get("issue_groups").is_none());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn day_board_refuses_ungranted_read_without_aggregate_disclosure(pool: PgPool) {
    let (org, user) = tenant(&pool, &["MEMBER"]).await;
    let member = ctx(&pool, org, user, &["MEMBER"], None).await;
    let (status, body) = member
        .call(
            "GET",
            "/api/v1/attendance/days?date=2026-10-06&mark=NO_RECORD",
            None,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "forbidden");
    assert!(body.get("issue_groups").is_none());
    assert!(body.get("ledger").is_none());
}

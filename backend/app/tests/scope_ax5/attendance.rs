// SPDX-License-Identifier: LicenseRef-Proprietary
//! Attendance preserves workplace admission and rejects filters beyond it.
#[path = "attendance_issues.rs"]
mod attendance_issues;

use super::support::Ctx;
use super::{FORBIDDEN, places, support, world};
use http::StatusCode;
use sqlx::PgPool;

/// Today's board, the month and each person's month show `own` and count no one else. A unit
/// outside is refused as a filter and a person outside as a read, neither is ever named, and
/// those of `foreign`, another tenant, answer as ones that do not exist.
pub(super) async fn reads_only(
    reader: &Ctx,
    own: &[&String],
    units: &[&String],
    people: &[&String],
    foreign: &places::Place,
) {
    let refusals = |outside: &[&String], theirs: &String| -> Vec<(String, StatusCode, &str)> {
        let ours = outside
            .iter()
            .map(|id| (id.to_string(), FORBIDDEN, "forbidden"));
        let nobody = uuid::Uuid::new_v4().to_string();
        let none =
            [theirs.clone(), nobody].map(|id| (id, StatusCode::NOT_FOUND, "scope_not_found"));
        ours.chain(none).collect()
    };
    let today = support::today_kst();
    let month = &today[..7];
    let mut own: Vec<&str> = own.iter().map(|id| id.as_str()).collect();
    own.sort_unstable();
    let ids = |rows: &[serde_json::Value]| {
        let mut ids: Vec<String> = rows
            .iter()
            .map(|row| row["employee_id"].as_str().unwrap().to_owned())
            .collect();
        ids.sort_unstable();
        ids
    };
    let board = format!("/api/v1/attendance/days?date={today}&rows=all");
    let grid = format!("/api/v1/attendance/month?month={month}");
    for path in [&board, &grid] {
        let (status, body) = reader.call("GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        let (count, rows) = if path == &board {
            let groups = body["groups"].as_array().unwrap();
            let rows = groups.iter().flat_map(|g| g["rows"].as_array().unwrap());
            (&body["ledger"]["people"], rows.cloned().collect())
        } else {
            (
                &body["people_total"],
                body["rows"].as_array().unwrap().clone(),
            )
        };
        assert_eq!(ids(&rows), own, "{path}");
        assert_eq!(count, own.len(), "{path}");
        for outside in people.iter().chain(units).chain(&[&foreign.1, &foreign.2]) {
            assert!(!body.to_string().contains(*outside), "{path}: {body}");
        }
        for (unit, expected, code) in refusals(units, &foreign.1) {
            let path = format!("{path}&unit_id={unit}");
            let (status, body) = reader.call("GET", &path, None).await;
            assert_eq!(status, expected, "{path}: {body}");
            assert_eq!(body["error"]["code"], code);
        }
    }
    let month_of = |id: &str| format!("/api/v1/attendance/people/{id}/month?month={month}");
    for person in own {
        let (status, body) = reader.call("GET", &month_of(person), None).await;
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    for (person, expected, code) in refusals(people, &foreign.2) {
        let (status, body) = reader.call("GET", &month_of(&person), None).await;
        assert_eq!(status, expected, "{body}");
        assert_eq!(body["error"]["code"], code);
        assert!(body.get("days").is_none());
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn day_board_refuses_filters_outside_a_workplace_grant(pool: PgPool) {
    let mut w = world(pool).await;
    let reader = w.holder("WORKPLACE", Some(&w.wp_a.clone())).await;
    let workplace_b: String =
        sqlx::query_scalar("SELECT id::text FROM workplaces WHERE legal_entity_id=$1::uuid")
            .bind(&w.le_b)
            .fetch_one(&w.pool)
            .await
            .unwrap();
    for (filter, inside, outside) in [
        ("workplace_id", &w.wp_a, &workplace_b),
        ("unit_id", &w.dept_x, &w.dept_b),
    ] {
        for (node, expected) in [(inside, StatusCode::OK), (outside, FORBIDDEN)] {
            let (status, body) = reader
                .call(
                    "GET",
                    &format!(
                        "/api/v1/attendance/days?date={}&{filter}={node}",
                        support::today_kst()
                    ),
                    None,
                )
                .await;
            assert_eq!(status, expected, "{filter}: {body}");
            if expected == FORBIDDEN {
                assert_eq!(body["error"]["code"], "forbidden");
                assert!(body.get("ledger").is_none());
                assert!(body.get("issue_groups").is_none());
            }
        }
    }
    // Grants add up: a department grant elsewhere brings its own people, and nobody else of
    // that workplace, another workplace or another tenant.
    let department_reader = w.holder("DEPARTMENT", Some(&w.dept_b.clone())).await;
    let mut tx = w.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE access_grants SET account_id=$1 WHERE org_id=$2 AND account_id=$3")
        .bind(reader.user.as_uuid())
        .bind(w.org)
        .bind(department_reader.user.as_uuid())
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let unit_b: String = sqlx::query_scalar(
        "SELECT org_unit_id::text FROM org_unit_placements WHERE workplace_id=$1::uuid AND represents_workplace",
    )
    .bind(&workplace_b)
    .fetch_one(&w.pool)
    .await
    .unwrap();
    let beside = w
        .person("B-002", &w.branch_b, &unit_b, Some((&w.le_b, &workplace_b)))
        .await;
    let (_, plant, planted) = w.sibling().await;
    let foreign = places::other_tenant(&w.pool).await;
    reads_only(
        &reader,
        &[&w.a1, &w.b1],
        &[&unit_b, &plant],
        &[&beside, &planted],
        &foreign,
    )
    .await;
    // Filtered to that workplace, the board holds the granted department's person alone.
    let path = format!(
        "/api/v1/attendance/days?date={}&rows=all&workplace_id={workplace_b}&unit_id={}",
        support::today_kst(),
        w.dept_b
    );
    let (status, body) = reader.call("GET", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["ledger"]["people"], 1);
    assert_eq!(body["groups"].as_array().unwrap().len(), 1);
    assert_eq!(body["groups"][0]["rows"][0]["employee_id"], w.b1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn weekly_totals_follow_the_cedar_workplace_read_set(pool: PgPool) {
    let mut w = world(pool).await;
    let reader = w.holder("WORKPLACE", Some(&w.wp_a.clone())).await;
    let today = time::Date::parse(
        &support::today_kst(),
        time::macros::format_description!("[year]-[month]-[day]"),
    )
    .unwrap();
    let monday = today - time::Duration::days(i64::from(today.weekday().number_days_from_monday()));
    let path = format!("/api/v1/attendance/week52?week_start={monday}");
    let (status, body) = reader.call("GET", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let rows = body["items"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{body}");
    assert_eq!(rows[0]["employee_id"], w.a1);
    assert_eq!(
        rows[0].get("recognized_hours"),
        Some(&serde_json::Value::Null)
    );
    assert_eq!(
        rows[0].get("overtime_hours"),
        Some(&serde_json::Value::Null)
    );
    let (status, body) = reader
        .call("GET", &format!("{path}&branch_id={}", w.branch_b), None)
        .await;
    assert_eq!(status, FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "forbidden");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn weekly_branch_without_workplaces_requires_tenant_read(pool: PgPool) {
    let mut w = world(pool).await;
    let reader = w.holder("WORKPLACE", Some(&w.wp_a.clone())).await;
    let branch: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO branches (org_id,region_id,name) SELECT org_id,region_id,'미배치 지점' FROM branches WHERE id=$1::uuid RETURNING id",
    ).bind(&w.branch_a).fetch_one(&w.pool).await.unwrap();
    let path = format!("/api/v1/attendance/week52?week_start=2026-10-26&branch_id={branch}");
    let (status, body) = reader.call("GET", &path, None).await;
    assert_eq!(status, FORBIDDEN, "{body}");
    assert_eq!(body["error"]["code"], "forbidden");
    assert!(body.get("items").is_none());
    let (status, body) = w.ops.call("GET", &path, None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["items"], serde_json::json!([]));
}

/// Someone who left stays with the readers of the department and the workplace they left from,
/// as the employee directory keeps them there, through their last day; nobody else gains them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leaver_stays_with_the_readers_of_the_place_they_left_from(pool: PgPool) {
    let mut w = world(pool).await;
    let (_, second_plant, _) = w.sibling().await;
    let own = [
        ("DEPARTMENT", w.dept_x.clone()),
        ("WORKPLACE", w.wp_a.clone()),
    ];
    let others = [
        ("DEPARTMENT", w.dept_y.clone()),
        ("DEPARTMENT", w.dept_b.clone()),
        ("DEPARTMENT", second_plant),
    ];
    let mut readers = Vec::new();
    for (theirs, grants) in [(true, own.as_slice()), (false, others.as_slice())] {
        for (kind, node) in grants {
            readers.push((theirs, *kind, w.holder(kind, Some(node)).await));
        }
    }
    let mut tx = w.pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    // Hired sixty days ago, and yesterday was the last day.
    for change in [
        "UPDATE employees SET hire_on = entity_today() - 60, exit_on = entity_today() - 1, \
          employment_status = 'EXITED' WHERE id = $1::uuid",
        "UPDATE employment_assignments SET valid_from = entity_today() - 60, valid_to = entity_today() \
          WHERE employee_id = $1::uuid AND superseded_at IS NULL",
        "UPDATE employee_lifecycle_events SET effective_date = entity_today() - 60 \
          WHERE employee_id = $1::uuid AND event_type = 'ONBOARD'",
    ] {
        let done = sqlx::query(change).bind(&w.a1).execute(&mut *tx).await;
        assert_eq!(done.unwrap().rows_affected(), 1, "{change}");
    }
    let (today, last_day): (String, String) =
        sqlx::query_as("SELECT entity_today()::text, (entity_today() - 1)::text")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    tx.commit().await.unwrap();

    let month = &last_day[..7];
    for (theirs, kind, reader) in &readers {
        for (path, rows, held) in [
            ("/api/v1/employees?limit=100".to_owned(), "/total", *theirs),
            (
                format!("/api/v1/attendance/month?month={month}"),
                "/people_total",
                *theirs,
            ),
            (
                format!("/api/v1/attendance/days?date={last_day}&rows=all"),
                "/ledger/people",
                *theirs,
            ),
            (
                format!("/api/v1/attendance/days?date={today}&rows=all"),
                "/ledger/people",
                false,
            ),
        ] {
            let (status, body) = reader.call("GET", &path, None).await;
            assert_eq!(status, StatusCode::OK, "{kind} {path}: {body}");
            assert_eq!(
                body.to_string().contains(&w.a1),
                held,
                "{kind} {path}: {body}"
            );
            if let Some(count) = body.pointer(rows).filter(|_| held && kind == &"DEPARTMENT") {
                assert_eq!(count, 1, "{kind} {path}: {body}");
            }
        }
        let path = format!("/api/v1/attendance/people/{}/month?month={month}", w.a1);
        let (status, body) = reader.call("GET", &path, None).await;
        if *theirs {
            assert_eq!(status, StatusCode::OK, "{kind}: {body}");
            let days = body["days"].as_array().unwrap();
            assert_eq!(days.last().unwrap()["date"], last_day.as_str(), "{kind}");
        } else {
            assert_eq!(status, FORBIDDEN, "{kind}: {body}");
            assert_eq!(body["error"]["code"], "forbidden");
        }
    }

    // The administrator of another tenant is told only that no such person exists.
    let (org, owner) = support::tenant(&w.pool, &["SUPER_ADMIN"]).await;
    let stranger = support::ctx(&w.pool, org, owner, &["SUPER_ADMIN"], None).await;
    let path = format!("/api/v1/attendance/people/{}/month?month={month}", w.a1);
    let (status, body) = stranger.call("GET", &path, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    assert_eq!(body["error"]["code"], "scope_not_found");
}

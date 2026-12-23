// SPDX-License-Identifier: LicenseRef-Proprietary
//! Weekly totals share the board's recognition and overtime; approvals are evidence only.
use super::save::{cell, paper, save, scheduled};
use super::support::{TestReads, key, seed};
use serde_json::json;
use sqlx::PgPool;
use time::macros::date;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn weekly_totals_match_grid_worked_time_and_preserve_unknown(owner: PgPool) {
    let w = scheduled(owner).await;
    w.store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![
                cell(&w, 0, date!(2026 - 10 - 06), "9-20"),
                cell(&w, 1, date!(2026 - 10 - 06), "결"),
                cell(&w, 2, date!(2026 - 10 - 06), "9-20"),
            ]),
        )
        .await
        .unwrap();
    sqlx::query("UPDATE employees SET hire_on='2026-10-06' WHERE id=$1")
        .bind(w.people[0])
        .execute(&w.owner)
        .await
        .unwrap();
    let workplace = w.workplaces[0];
    let scoped = w
        .store
        .week52_inputs(&w.hr(), date!(2026 - 10 - 05), None, move |_| {
            Box::pin(async move {
                Ok(Box::new(move |target| {
                    Ok(match target {
                        console_attendance_adapter_postgres::BoardReadTarget::Person {
                            workplace: Some(id),
                        } => id == workplace,
                        _ => false,
                    })
                })
                    as console_attendance_adapter_postgres::BoardReadAccess)
            })
        })
        .await
        .unwrap();
    assert!(
        scoped.iter().any(|r| r.employee_id == w.people[0]),
        "a midweek hire stays in its workplace read set"
    );
    let read = || async {
        w.store
            .week52_inputs(&w.hr(), date!(2026 - 10 - 05), None, |_| {
                Box::pin(async {
                    Ok(Box::new(|_| Ok(true))
                        as console_attendance_adapter_postgres::BoardReadAccess)
                })
            })
            .await
            .unwrap()
    };
    let rows = read().await;
    let row =
        |id| serde_json::to_value(rows.iter().find(|r| r.employee_id == id).unwrap()).unwrap();
    assert_eq!(row(w.people[0])["recognized_minutes"], json!(600));
    assert_eq!(row(w.people[0])["overtime_minutes"], json!(120));
    assert_eq!(row(w.people[1])["recognized_minutes"], json!(0));
    assert_eq!(row(w.people[1])["overtime_minutes"], json!(0));
    assert!(row(w.people[2])["recognized_minutes"].is_null());
    assert!(row(w.people[2])["overtime_minutes"].is_null());
    let grid = w
        .store
        .month_grid(
            &w.hr(),
            console_attendance_adapter_postgres::GridQuery {
                month: "2026-10".into(),
                limit: 100,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let grid = grid
        .rows
        .iter()
        .find(|r| r.employee_id == w.people[0])
        .unwrap();
    assert_eq!(grid.totals.recognised, 600);
    assert_eq!(grid.totals.outside_scheduled, 120);
    assert_eq!(
        row(w.people[0])["recognized_minutes"],
        json!(grid.totals.recognised)
    );
    assert_eq!(
        row(w.people[0])["overtime_minutes"],
        json!(grid.totals.overtime_minutes)
    );
    let (org, employee, actor) = (w.org, w.people[0], w.admin);
    seed(&w.owner, format!("INSERT INTO attendance_exceptions (org_id,id,code,kind,status,employee_id,work_date,detail,idempotency_key,request_fingerprint,created_by)
      VALUES ('{org}','00000000-0000-4000-8000-000000000901','AT-WEEK','UNAPPROVED_OVERTIME','RESOLVED','{employee}','2026-10-06','verified work','weekly-approved-work',repeat('a',64),'{actor}');
      INSERT INTO attendance_exception_resolutions (org_id,exception_id,action,reason,linked_work_ref,ot_hours,actor_user_id)
      VALUES ('{org}','00000000-0000-4000-8000-000000000901','APPROVE_OVERTIME','verified','work',1.25,'{actor}');")).await;
    let rows = read().await;
    let row =
        serde_json::to_value(rows.iter().find(|r| r.employee_id == employee).unwrap()).unwrap();
    assert_eq!(row["recognized_minutes"], json!(600));
    assert_eq!(row["overtime_minutes"], json!(120));
    // An approval cannot create worked time.
    seed(
        &w.owner,
        "UPDATE attendance_exception_resolutions SET ot_hours=9".into(),
    )
    .await;
    let rows = read().await;
    let row =
        serde_json::to_value(rows.iter().find(|r| r.employee_id == employee).unwrap()).unwrap();
    assert_eq!(row["recognized_minutes"], json!(600));
    assert_eq!(row["overtime_minutes"], json!(120));
    seed(
        &w.owner,
        "UPDATE attendance_exception_resolutions SET ot_hours=NULL".into(),
    )
    .await;
    let rows = read().await;
    let row =
        serde_json::to_value(rows.iter().find(|r| r.employee_id == employee).unwrap()).unwrap();
    assert_eq!(row["recognized_minutes"], json!(600));
    assert_eq!(row["overtime_minutes"], json!(120));
    let rows = w
        .store
        .week52_inputs(&w.hr(), date!(2026 - 10 - 12), None, |_| {
            Box::pin(async {
                Ok(Box::new(|_| Ok(true)) as console_attendance_adapter_postgres::BoardReadAccess)
            })
        })
        .await
        .unwrap();
    for row in rows {
        let row = serde_json::to_value(row).unwrap();
        assert!(row.get("recognized_minutes").unwrap().is_null());
        assert!(row.get("overtime_minutes").unwrap().is_null());
    }
    w.store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![cell(&w, 1, date!(2026 - 10 - 07), "9-")]),
        )
        .await
        .unwrap();
    let rows = read().await;
    let partial =
        serde_json::to_value(rows.iter().find(|r| r.employee_id == w.people[1]).unwrap()).unwrap();
    assert_eq!(
        partial.get("recognized_minutes"),
        Some(&serde_json::Value::Null)
    );
    seed(
        &w.owner,
        "UPDATE attendance_exception_resolutions SET ot_hours=1.25".into(),
    )
    .await;
    let entry = sqlx::query_scalar("SELECT id FROM attendance_entries WHERE employee_id=$1")
        .bind(employee)
        .fetch_one(&w.owner)
        .await
        .unwrap();
    w.store
        .void_entry(
            &w.hr(),
            &key(),
            entry,
            console_attendance_application::records::VoidInput {
                reason: "다른 사람 기록".into(),
                evidence: paper(),
            },
        )
        .await
        .unwrap();
    let rows = read().await;
    let voided =
        serde_json::to_value(rows.iter().find(|r| r.employee_id == employee).unwrap()).unwrap();
    assert_eq!(
        voided.get("recognized_minutes"),
        Some(&serde_json::Value::Null)
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn week52_bounded_sql_preserves_prefix_and_suffix_pairing_errors(owner: PgPool) {
    use console_attendance_adapter_postgres::AttendanceStoreError;
    use time::{Duration, UtcOffset};

    let w = scheduled(owner).await;
    let week_start = date!(2026 - 10 - 05);
    let week_start_at = week_start
        .with_hms(0, 0, 0)
        .unwrap()
        .assume_offset(UtcOffset::from_hms(9, 0, 0).unwrap());

    let insert_punch = |emp: uuid::Uuid, kind: &'static str, offset_hours: i64, tag: &str| {
        let occurred_at = week_start_at + Duration::hours(offset_hours);
        let work_date = occurred_at.date();
        let state_after = if kind == "CLOCK_IN" {
            "CLOCKED_IN"
        } else {
            "OFF_DUTY"
        };
        let pool = w.owner.clone();
        let org = w.org;
        let actor = w.admin;
        let key = format!("week52-punch-{tag}");
        async move {
            sqlx::query(
                "INSERT INTO employee_attendance_records \
                 (org_id, employee_id, actor_user_id, kind, occurred_at, work_date, state_after, idempotency_key) \
                 VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
            )
            .bind(org)
            .bind(emp)
            .bind(actor)
            .bind(kind)
            .bind(occurred_at)
            .bind(work_date)
            .bind(state_after)
            .bind(key)
            .execute(&pool)
            .await
            .unwrap();
        }
    };

    // Employee 0: historical closed shift + valid shift crossing -48h boundary (-60h -> +5h).
    insert_punch(w.people[0], "CLOCK_IN", -300, "e0-hist-in").await;
    insert_punch(w.people[0], "CLOCK_OUT", -292, "e0-hist-out").await;
    insert_punch(w.people[0], "CLOCK_IN", -60, "e0-in").await;
    insert_punch(w.people[0], "CLOCK_OUT", 5, "e0-out").await;

    let read = || async {
        w.store
            .week52_inputs(&w.hr(), week_start, None, |_| {
                Box::pin(async {
                    Ok(Box::new(|_| Ok(true))
                        as console_attendance_adapter_postgres::BoardReadAccess)
                })
            })
            .await
    };

    let rows = read().await.unwrap();
    let emp0 = rows.iter().find(|r| r.employee_id == w.people[0]).unwrap();
    assert_eq!(emp0.current_minutes, 5 * 60);

    // Employee 1: repeated CLOCK_IN before -48h followed by an in-week CLOCK_OUT.
    // The bounded SQL window must preserve the invalid prefix rather than silently
    // pairing (-50h IN, +5h OUT).
    insert_punch(w.people[1], "CLOCK_IN", -60, "e1-in-1").await;
    insert_punch(w.people[1], "CLOCK_IN", -50, "e1-in-2").await;
    insert_punch(w.people[1], "CLOCK_OUT", 5, "e1-out").await;
    assert!(matches!(read().await, Err(AttendanceStoreError::Conflict)));

    // Fix employee 1 by using a fresh employee (employee 2) to verify suffix anomalies too:
    // trailing unclosed CLOCK_IN after +48h still fails closed when employee 1 is removed from scope.
    let mut tx = w.owner.begin().await.unwrap();
    sqlx::query("UPDATE employees SET employment_status = 'EXITED' WHERE id = $1")
        .bind(w.people[1])
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert!(read().await.is_ok());

    insert_punch(w.people[2], "CLOCK_IN", 10, "e2-in").await;
    insert_punch(w.people[2], "CLOCK_OUT", 18, "e2-out").await;
    insert_punch(w.people[2], "CLOCK_IN", 300, "e2-suffix-open").await;
    assert!(matches!(read().await, Err(AttendanceStoreError::Conflict)));
}

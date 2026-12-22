// SPDX-License-Identifier: LicenseRef-Proprietary
//! June reopened and locked again, its close no longer holding someone the run read it for:
//! a leaver leaves the run, and anyone else waits until a close holds them.
use super::*;

/// Supersedes the employee's assignment with one at `workplace` from 2000-01-01.
async fn place(pool: &PgPool, org: OrgId, employee: Uuid, entity: Uuid, workplace: Uuid) {
    sqlx::query(
        "WITH retired AS (UPDATE employment_assignments SET superseded_at = now() \
           WHERE org_id = $1 AND employee_id = $2 AND superseded_at IS NULL RETURNING id) \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, command_id) \
         SELECT $1, $2, $3, $4, DATE '2000-01-01', 'MIGRATION', gen_random_uuid() \
         FROM (SELECT count(*) FROM retired) settled",
    )
    .bind(*org.as_uuid())
    .bind(employee)
    .bind(entity)
    .bind(workplace)
    .execute(pool)
    .await
    .unwrap();
}

/// Two workplaces of one legal entity, each under its own branch: (entity, [workplace], [branch]).
async fn two_workplaces(pool: &PgPool, org: OrgId) -> (Uuid, [Uuid; 2], [Uuid; 2]) {
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode) \
         VALUES ($1, gen_random_uuid(), true, 'MIGRATION') RETURNING id",
    )
    .bind(*org.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    let mut places = [(Uuid::nil(), Uuid::nil()); 2];
    for (i, name) in ["A", "B"].iter().enumerate() {
        places[i] = sqlx::query_as(
            "WITH region AS (INSERT INTO regions (name, org_id) VALUES ('Region ' || $3, $1) RETURNING id), \
             branch AS (INSERT INTO branches (region_id, name, org_id) SELECT id, 'Branch ' || $3, $1 FROM region RETURNING id) \
             INSERT INTO workplaces (org_id, id, legal_entity_id, default_branch_id, needs_confirmation, created_change_mode) \
             SELECT $1, gen_random_uuid(), $2, id, true, 'MIGRATION' FROM branch RETURNING id, default_branch_id",
        )
        .bind(*org.as_uuid())
        .bind(entity)
        .bind(*name)
        .fetch_one(pool)
        .await
        .unwrap();
    }
    let ([a, b], [ba, bb]) = ([places[0].0, places[1].0], [places[0].1, places[1].1]);
    (entity, [a, b], [ba, bb])
}

/// June reopened to move Eve to workplace B, whose June is not closed: workplace A's close,
/// taken again when June locks, no longer holds her, though she is still employed. Her line is
/// refused as `ATTENDANCE_NOT_CLOSED` and the run waits; closing workplace B's June holds her,
/// and the run recalculates and goes on to approval with her pay.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_moved_out_of_the_close_waits_until_their_workplace_closes(pool: PgPool) {
    let w = open_june(&pool).await;
    let (entity, [a, b], [branch_a, branch_b]) = two_workplaces(&pool, w.org).await;
    close_june(&pool, &w, Some(branch_a)).await;
    let import_row: Uuid = sqlx::query_scalar(
        "SELECT source_data_import_row_ids[1] FROM payroll_draft_lines WHERE employee_id = $1",
    )
    .bind(w.dana)
    .fetch_one(&pool)
    .await
    .unwrap();
    let eve = seed_employee(&pool, w.org, "Eve").await;
    seed_calculable_line(&pool, w.org, w.run, eve, import_row).await;
    sqlx::query(
        "UPDATE payroll_draft_lines SET attendance_source_row_count = 0 WHERE employee_id = $1",
    )
    .bind(eve)
    .execute(&pool)
    .await
    .unwrap();
    place(&pool, w.org, w.dana, entity, a).await;
    place(&pool, w.org, eve, entity, a).await;
    let (status, closed) = w
        .post(&w.token, "close-attendance", Some(json!({"attest": true})))
        .await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    w.read_the_close(&pool).await;
    let (status, calculated) = w.post(&w.token, "calculate", None).await;
    assert_eq!(status, StatusCode::OK, "{calculated}");

    let relock_at = OffsetDateTime::now_utc() + Duration::seconds(2);
    reopen(&pool, &w, relock_at).await;
    place(&pool, w.org, eve, entity, b).await;
    w.relock(&pool, relock_at).await;
    let (status, recalculated) = w.post(&w.token, "calculate", None).await;
    assert_eq!(status, StatusCode::OK, "{recalculated}");
    let blockers: Value = sqlx::query_scalar(
        "SELECT blockers FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(w.run)
    .bind(eve)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(blockers, json!(["ATTENDANCE_NOT_CLOSED"]));
    w.confirm().await;
    let (status, waiting) = w.post(&w.token, "submit", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{waiting}");
    assert_eq!(waiting["error"]["code"], "attendance_changed");

    close_june(&pool, &w, Some(branch_b)).await;
    let (status, recalculated) = w.post(&w.token, "calculate", None).await;
    assert_eq!(status, StatusCode::OK, "{recalculated}");
    let lines: Vec<(String, Value)> = sqlx::query_as(
        "SELECT calculation_status, blockers FROM payroll_draft_lines WHERE run_id = $1 ORDER BY employee_id = $2",
    )
    .bind(w.run)
    .bind(eve)
    .fetch_all(&pool)
    .await
    .unwrap();
    let ready = ("READY_FOR_REVIEW".to_owned(), json!([]));
    assert_eq!(lines, vec![ready.clone(), ready]);
    w.approve().await;
}

/// June reopened to record that Eve left at the end of May: the close taken when June is locked
/// again no longer holds her. The recalculation takes Dana's time from the new close, Eve leaves
/// the run as the roster retracts a leaver, and the run is submitted without her. Her exit date
/// corrected, its approval waits for a calculation, which puts her line back with its open exception.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leaver_the_month_closed_again_no_longer_holds_leaves_the_run(pool: PgPool) {
    let w = closed_june(&pool).await;
    let import_row: Uuid = sqlx::query_scalar(
        "SELECT source_data_import_row_ids[1] FROM payroll_draft_lines WHERE employee_id = $1",
    )
    .bind(w.dana)
    .fetch_one(&pool)
    .await
    .unwrap();
    let eve = seed_employee(&pool, w.org, "Eve").await;
    seed_calculable_line(&pool, w.org, w.run, eve, import_row).await;
    sqlx::query(
        "UPDATE payroll_draft_lines SET attendance_source_row_count = 0 WHERE employee_id = $1",
    )
    .bind(eve)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, valid_from, cause, command_id) \
         VALUES ($1, $2, DATE '2000-01-01', 'MIGRATION_UNMAPPED', gen_random_uuid())",
    )
    .bind(*w.org.as_uuid())
    .bind(eve)
    .execute(&pool)
    .await
    .unwrap();
    let (status, closed) = w
        .post(&w.token, "close-attendance", Some(json!({"attest": true})))
        .await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    w.read_the_close(&pool).await;
    let (status, calculated) = w.post(&w.token, "calculate", None).await;
    assert_eq!(status, StatusCode::OK, "{calculated}");

    let relock_at = OffsetDateTime::now_utc() + Duration::seconds(2);
    reopen(&pool, &w, relock_at).await;
    sqlx::query(
        "UPDATE employees SET exit_on = DATE '2026-05-31', employment_status = 'EXITED' WHERE id = $1",
    )
    .bind(eve)
    .execute(&pool)
    .await
    .unwrap();
    w.relock(&pool, relock_at).await;
    let (status, recalculated) = w.post(&w.token, "calculate", None).await;
    assert_eq!(status, StatusCode::OK, "{recalculated}");
    let lines: Vec<(Uuid, String, Vec<Uuid>)> = sqlx::query_as(
        "SELECT employee_id, calculation_status, attendance_snapshot_ids FROM payroll_draft_lines \
         WHERE run_id = $1 ORDER BY employee_id = $2",
    )
    .bind(w.run)
    .bind(eve)
    .fetch_all(&pool)
    .await
    .unwrap();
    let current = current_snapshot_ids(&pool).await;
    assert_eq!(
        lines,
        vec![
            (w.dana, "READY_FOR_REVIEW".to_owned(), current),
            (eve, "VOID".to_owned(), lines[1].2.clone()),
        ]
    );
    // The calculation that took her line out names it in its audit record.
    let retracted: Vec<Value> = sqlx::query_scalar(
        "SELECT after_snap->'retracted_lines' FROM audit_events \
         WHERE action = 'payroll_run.calculate' AND target_id = $1::text ORDER BY occurred_at",
    )
    .bind(w.run)
    .fetch_all(&pool)
    .await
    .unwrap();
    let eve_line: Uuid = sqlx::query_scalar(
        "SELECT id FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(w.run)
    .bind(eve)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(retracted, vec![json!([]), json!([eve_line])]);
    // Her line held disputed overtime, which nobody could resolve off the run: it is neither
    // listed nor counted, and holds nothing.
    sqlx::query(
        "UPDATE payroll_run_exceptions SET status = 'OPEN', resolved_at = NULL, resolved_by = NULL, \
           detail = detail || '{\"attendance_holds\": [{}]}'::jsonb WHERE line_id = $1",
    )
    .bind(eve_line)
    .execute(&pool)
    .await
    .unwrap();
    let path = format!("/api/v1/payroll/runs/{}/exceptions", w.run);
    let (_, listed) = send(&w.rt, &w.keys, "GET", &path, &w.token, None).await;
    assert_eq!(
        (
            &listed["total"],
            &listed["open"],
            listed["items"].as_array().map(Vec::len)
        ),
        (&json!(1), &json!(1), Some(1)),
        "{listed}"
    );
    assert_eq!(listed["items"][0]["employee_id"], json!(w.dana));
    w.confirm().await;
    let (status, submitted) = w.post(&w.token, "submit", None).await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    sqlx::query("UPDATE employees SET exit_on = NULL, employment_status = 'ACTIVE' WHERE id = $1")
        .bind(eve)
        .execute(&pool)
        .await
        .unwrap();
    let decision = Some(json!({"decision": "APPROVE"}));
    let (status, waiting) = w.post(&w.decider_token, "decision", decision).await;
    assert_eq!(status, StatusCode::CONFLICT, "{waiting}");
    assert_eq!(waiting["error"]["code"], "attendance_changed");
    let (status, withdrawn) = w.post(&w.token, "withdraw", None).await;
    assert_eq!(status, StatusCode::OK, "{withdrawn}");
    let (status, recalculated) = w.post(&w.token, "calculate", None).await;
    assert_eq!(status, StatusCode::OK, "{recalculated}");
    let restored: Value = sqlx::query_scalar(
        "SELECT after_snap->'restored_lines' FROM audit_events \
         WHERE action = 'payroll_run.calculate' AND target_id = $1::text ORDER BY occurred_at DESC LIMIT 1",
    )
    .bind(w.run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(restored, json!([eve_line]));
    let (_, listed) = send(&w.rt, &w.keys, "GET", &path, &w.token, None).await;
    assert_eq!(
        (&listed["total"], &listed["open"]),
        (&json!(2), &json!(1)),
        "{listed}"
    );
    assert_eq!(listed["items"][0]["employee_id"], json!(eve));
}

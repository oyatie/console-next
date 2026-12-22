use super::*;

// A month reopened and locked again, read and closed through the same snapshots.
#[path = "reopened_month.rs"]
mod reopened_month;

// The full-database snapshot catches a verdict cached anywhere, including in an audit row.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn close_preflight_persists_no_verdict_only_its_read_audit(pool: PgPool) {
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let executive = seed_user(&pool, org, "EXECUTIVE", None).await;
    let employee = seed_employee(&pool, org, "Alice").await;
    let run = seed_run(&pool, org, executive).await;
    let import_row = seed_verified_import_row(&pool, org).await;
    seed_calculable_line(&pool, org, run, employee, import_row).await;
    seed_period_lock(&pool, org).await;

    // Warm session activity before the all-table snapshot so it cannot mask a preflight write.
    pay_view::grant_view(&pool, org, executive, None).await;
    let token = keys.token(&pool, executive, org, "EXECUTIVE").await;
    let (status, body) = send(
        &rt,
        &keys,
        "GET",
        &format!("/api/v1/payroll/runs/{run}"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let before = snapshot_db(&pool).await;
    for table in [
        "public.payroll_draft_runs",
        "public.payroll_draft_lines",
        "public.audit_events",
        "public.workflow_outbox_events",
        "public.period_locks",
    ] {
        assert!(
            before.digests.contains_key(table),
            "{table} must be watched by the snapshot"
        );
    }
    for table in [
        "public.payroll_draft_runs",
        "public.payroll_draft_lines",
        "public.period_locks",
    ] {
        assert!(
            !before.digests[table].starts_with("0:"),
            "{table} must already hold rows for the digest to be able to change, got {:?}",
            before.digests[table]
        );
    }

    for pass in 1..=2 {
        let (status, preflight) = send(
            &rt,
            &keys,
            "GET",
            &format!("/api/v1/payroll/runs/{run}/close-preflight"),
            &token,
            None,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "pass {pass}: {preflight}");
        assert_eq!(
            preflight["can_close"], true,
            "pass {pass} must reach the can_close branch: {preflight}"
        );
    }
    let after = snapshot_db(&pool).await;
    assert_only_the_read_audit_changed(&before, &after, "can_close = true", 2);

    sqlx::query(
        "UPDATE period_locks SET unlocked_at = now(), unlock_reason = '동결창 해제' \
         WHERE domain = 'payroll'",
    )
    .execute(&pool)
    .await
    .unwrap();
    let before = snapshot_db(&pool).await;
    let (status, blocked) = send(
        &rt,
        &keys,
        "GET",
        &format!("/api/v1/payroll/runs/{run}/close-preflight"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{blocked}");
    assert_eq!(
        blocked["can_close"], false,
        "must reach the blocked branch: {blocked}"
    );
    let after = snapshot_db(&pool).await;
    assert_only_the_read_audit_changed(&before, &after, "blocked", 1);

    let before = snapshot_db(&pool).await;
    let missing = Uuid::new_v4();
    let (status, body) = send(
        &rt,
        &keys,
        "GET",
        &format!("/api/v1/payroll/runs/{missing}/close-preflight"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
    let after = snapshot_db(&pool).await;
    let changed = changed_tables(&before.digests, &after.digests);
    assert!(
        changed.is_empty(),
        "a 404 preflight must persist nothing at all; changed: {changed:?}"
    );

    let reads: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM audit_events \
         WHERE action = 'payroll_run.preflight_read' AND target_id = $1",
    )
    .bind(run.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(reads, 3, "every preflight that read a run must be audited");
    let receipt: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT close_receipt FROM payroll_draft_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(
        receipt.is_none(),
        "preflight must not stash a verdict on the run: {receipt:?}"
    );
}

async fn current_snapshots(pool: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM attendance_close_snapshots WHERE superseded_at IS NULL",
    )
    .fetch_one(pool)
    .await
    .unwrap()
}

/// The read judges a month closed before snapshots existed on the snapshot the close would
/// take, so its verdict is the close's: refused while someone the snapshot leaves out has
/// nothing for the month, and closeable, naming the month, once only the snapshot holds the
/// rest. The read keeps no snapshot; the close does.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_close_check_and_the_close_agree_on_a_month_awaiting_its_snapshot(pool: PgPool) {
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let executive = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, executive, None).await;
    let token = keys.token(&pool, executive, org, "EXECUTIVE").await;
    let run = seed_run(&pool, org, executive).await;
    let import_row = seed_verified_import_row(&pool, org).await;
    let alice = seed_employee(&pool, org, "Alice").await;
    seed_calculable_line(&pool, org, run, alice, import_row).await;
    // Bob has no imported attendance, and no placement the attendance close would cover.
    let bob = seed_employee(&pool, org, "Bob").await;
    seed_calculable_line(&pool, org, run, bob, import_row).await;
    let material = |rows: i32| {
        sqlx::query("UPDATE payroll_draft_lines SET attendance_source_row_count = $2 WHERE employee_id = $1")
            .bind(bob)
            .bind(rows)
            .execute(&pool)
    };
    material(0).await.unwrap();
    // Dana has no imported attendance either, but a placement: the close's snapshot holds her.
    let dana = seed_employee(&pool, org, "Dana").await;
    seed_calculable_line(&pool, org, run, dana, import_row).await;
    sqlx::query(
        "UPDATE payroll_draft_lines SET attendance_source_row_count = 0 WHERE employee_id = $1",
    )
    .bind(dana)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, valid_from, cause, command_id) \
         VALUES ($1, $2, DATE '2000-01-01', 'MIGRATION_UNMAPPED', gen_random_uuid())",
    )
    .bind(*org.as_uuid())
    .bind(dana)
    .execute(&pool)
    .await
    .unwrap();
    seed_period_lock(&pool, org).await;
    sqlx::query(
        "INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id) \
         SELECT org_id, period_start, '{}'::jsonb, $2, id FROM period_locks WHERE org_id = $1",
    )
    .bind(*org.as_uuid())
    .bind(*executive.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let check_path = format!("/api/v1/payroll/runs/{run}/close-preflight");
    let close_path = format!("/api/v1/payroll/runs/{run}/close-attendance");
    let read = || send(&rt, &keys, "GET", &check_path, &token, None);
    let close = || {
        send(
            &rt,
            &keys,
            "POST",
            &close_path,
            &token,
            Some(json!({"attest": true})),
        )
    };

    let (status, verdict) = read().await;
    assert_eq!(
        (status, &verdict["can_close"]),
        (StatusCode::OK, &json!(false)),
        "{verdict}"
    );
    assert_eq!(
        current_snapshots(&pool).await,
        0,
        "a read keeps no snapshot"
    );
    let (status, refused) = close().await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"]["code"], "preflight_blocked");
    assert_eq!(refused["error"]["details"]["checks"], verdict["checks"]);
    assert_eq!(
        current_snapshots(&pool).await,
        0,
        "a refused close keeps no snapshot"
    );

    material(1).await.unwrap();
    let (status, verdict) = read().await;
    assert_eq!(
        (status, &verdict["can_close"]),
        (StatusCode::OK, &json!(true)),
        "{verdict}"
    );
    assert_eq!(
        verdict["checks"][0]["note"], "snapshot_pending:2026-06",
        "{verdict}"
    );
    assert_eq!(
        current_snapshots(&pool).await,
        0,
        "a read keeps no snapshot"
    );
    let (status, closed) = close().await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    assert_eq!(
        current_snapshots(&pool).await,
        1,
        "the close keeps the snapshot it judged on"
    );
}

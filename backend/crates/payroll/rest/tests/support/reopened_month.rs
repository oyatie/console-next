use super::*;
use console_platform_db::period_lock::{UnlockWrite, unlock_in_tx};

/// A June run whose one line (Dana's) has no imported attendance: only the attendance close's
/// snapshot holds her month. June is closed under the org's payroll lock.
struct ReopenedMonth {
    keys: Keys,
    rt: PgPool,
    org: OrgId,
    submitter: UserId,
    token: String,
    run: Uuid,
    lock: Uuid,
}

async fn closed_june(pool: &PgPool) -> ReopenedMonth {
    let keys = Keys::generate();
    let rt = runtime_role_pool(pool).await;
    let org = OrgId::one();
    seed_org(pool, org).await;
    let submitter = seed_user(pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(pool, org, submitter, None).await;
    let token = keys.token(pool, submitter, org, "EXECUTIVE").await;
    let run = seed_run(pool, org, submitter).await;
    let import_row = seed_verified_import_row(pool, org).await;
    let dana = seed_employee(pool, org, "Dana").await;
    seed_calculable_line(pool, org, run, dana, import_row).await;
    sqlx::query(
        "UPDATE payroll_draft_lines SET attendance_source_row_count = 0 WHERE employee_id = $1",
    )
    .bind(dana)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, valid_from, cause, command_id) \
         VALUES ($1, $2, DATE '2000-01-01', 'MIGRATION_UNMAPPED', gen_random_uuid())",
    )
    .bind(*org.as_uuid())
    .bind(dana)
    .execute(pool)
    .await
    .unwrap();
    seed_period_lock(pool, org).await;
    let lock: Uuid = sqlx::query_scalar(
        "INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id) \
         SELECT org_id, period_start, '{}'::jsonb, $2, id FROM period_locks WHERE org_id = $1 \
         RETURNING period_lock_id",
    )
    .bind(*org.as_uuid())
    .bind(*submitter.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    ReopenedMonth {
        keys,
        rt,
        org,
        submitter,
        token,
        run,
        lock,
    }
}

async fn org_tx<'a>(pool: &'a PgPool, org: OrgId) -> sqlx::Transaction<'a, sqlx::Postgres> {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(org.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx
}

/// June's snapshot, as an attendance close takes it.
async fn take_june_snapshot(pool: &PgPool, w: &ReopenedMonth) {
    let mut tx = org_tx(pool, w.org).await;
    console_attendance_adapter_postgres::ensure_close_snapshots(
        &mut tx,
        *w.org.as_uuid(),
        date!(2026 - 06 - 01),
        date!(2026 - 06 - 30),
        *w.submitter.as_uuid(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Reopens June for a correction, to lock again at `relock_at`.
async fn reopen(pool: &PgPool, w: &ReopenedMonth, relock_at: OffsetDateTime) {
    let mut tx = org_tx(pool, w.org).await;
    unlock_in_tx(
        &mut tx,
        w.lock,
        &UnlockWrite {
            unlocked_by: *w.submitter.as_uuid(),
            approved_by: None,
            step_up_assertion_id: Uuid::new_v4(),
            reason_code: "RETRO_CORRECTION",
            note: Some("correction"),
            relock_at,
            review_required: true,
        },
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn current_snapshot_ids(pool: &PgPool) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT id FROM attendance_close_snapshots WHERE superseded_at IS NULL ORDER BY id",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

/// A month reopened and still open: the close would retire its snapshot and take none, so the
/// read refuses as the close does, and neither replaces the snapshot.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_close_check_and_the_close_agree_on_a_reopened_month(pool: PgPool) {
    let w = closed_june(&pool).await;
    take_june_snapshot(&pool, &w).await;
    let snapshots = current_snapshot_ids(&pool).await;
    assert_eq!(snapshots.len(), 1);
    let check_path = format!("/api/v1/payroll/runs/{}/close-preflight", w.run);
    let (status, verdict) = send(&w.rt, &w.keys, "GET", &check_path, &w.token, None).await;
    assert_eq!(status, StatusCode::OK, "{verdict}");
    assert_eq!(verdict["checks"][0]["ok"], json!(true), "{verdict}");

    reopen(&pool, &w, OffsetDateTime::now_utc() + Duration::days(1)).await;
    let (status, verdict) = send(&w.rt, &w.keys, "GET", &check_path, &w.token, None).await;
    assert_eq!(status, StatusCode::OK, "{verdict}");
    assert_eq!(
        (&verdict["can_close"], &verdict["checks"][0]["ok"]),
        (&json!(false), &json!(false)),
        "{verdict}"
    );
    let (status, refused) = send(
        &w.rt,
        &w.keys,
        "POST",
        &format!("/api/v1/payroll/runs/{}/close-attendance", w.run),
        &w.token,
        Some(json!({"attest": true})),
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"]["details"]["checks"], verdict["checks"]);
    assert_eq!(current_snapshot_ids(&pool).await, snapshots);
}

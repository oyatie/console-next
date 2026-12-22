// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_platform_db::period_lock::{UnlockWrite, relock_expired_in_tx, unlock_in_tx};

/// A June run whose one line (Dana's) has no imported attendance: only the attendance close's
/// snapshot holds her month. June is closed under the org's payroll lock.
struct ReopenedMonth {
    keys: Keys,
    rt: PgPool,
    org: OrgId,
    submitter: UserId,
    token: String,
    decider_token: String,
    run: Uuid,
    dana: Uuid,
    lock: Uuid,
}

async fn closed_june(pool: &PgPool) -> ReopenedMonth {
    let keys = Keys::generate();
    let rt = runtime_role_pool(pool).await;
    let org = OrgId::one();
    seed_org(pool, org).await;
    let submitter = seed_user(pool, org, "EXECUTIVE", None).await;
    let decider = seed_user(pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(pool, org, submitter, None).await;
    pay_view::grant_manage(pool, org, decider, None).await;
    let token = keys.token(pool, submitter, org, "EXECUTIVE").await;
    let decider_token = keys.token(pool, decider, org, "EXECUTIVE").await;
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
        decider_token,
        run,
        dana,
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

impl ReopenedMonth {
    async fn post(&self, token: &str, action: &str, body: Option<Value>) -> (StatusCode, Value) {
        let path = format!("/api/v1/payroll/runs/{}/{action}", self.run);
        send(&self.rt, &self.keys, "POST", &path, token, body).await
    }

    /// Hand-sets every line to read the close's current snapshots, as a pay group's roster does.
    async fn read_the_close(&self, pool: &PgPool) -> Vec<Uuid> {
        let first = current_snapshot_ids(pool).await;
        assert_eq!(first.len(), 1);
        sqlx::query(
            "UPDATE payroll_draft_lines SET time_source = 'CLOSED_ATTENDANCE', attendance_snapshot_ids = $2 \
             WHERE run_id = $1",
        )
        .bind(self.run)
        .bind(&first)
        .execute(pool)
        .await
        .unwrap();
        first
    }

    /// Locks June again once its reopening lapses at `relock_at`.
    async fn relock(&self, pool: &PgPool, relock_at: OffsetDateTime) {
        let wait = relock_at - OffsetDateTime::now_utc() + Duration::milliseconds(100);
        tokio::time::sleep(wait.try_into().unwrap_or_default()).await;
        let mut tx = org_tx(pool, self.org).await;
        assert_eq!(relock_expired_in_tx(&mut tx).await.unwrap().len(), 1);
        tx.commit().await.unwrap();
    }

    /// Confirms every exception, submits and approves the run.
    async fn approve(&self) {
        let path = format!("/api/v1/payroll/runs/{}/exceptions", self.run);
        let (status, exceptions) =
            send(&self.rt, &self.keys, "GET", &path, &self.token, None).await;
        assert_eq!(status, StatusCode::OK, "{exceptions}");
        for item in exceptions["items"].as_array().unwrap() {
            let path = format!("exceptions/{}/resolve", item["id"].as_str().unwrap());
            let confirm = Some(json!({"action": "CONFIRM"}));
            let (status, body) = self.post(&self.token, &path, confirm).await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
        let (status, submitted) = self.post(&self.token, "submit", None).await;
        assert_eq!(status, StatusCode::OK, "{submitted}");
        let decision = Some(json!({"decision": "APPROVE"}));
        let (status, approved) = self.post(&self.decider_token, "decision", decision).await;
        assert_eq!(status, StatusCode::OK, "{approved}");
        assert_eq!(approved["run"]["status"], "APPROVED");
    }
}

/// A month reopened for a correction and locked again: the run that read its first close
/// recalculates on the close's new snapshot and goes on to approval, instead of staying
/// refused as `attendance_changed` for good.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_recalculates_on_a_month_reopened_and_locked_again(pool: PgPool) {
    let w = closed_june(&pool).await;
    let (status, closed) = w
        .post(&w.token, "close-attendance", Some(json!({"attest": true})))
        .await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    let first = w.read_the_close(&pool).await;
    let (status, calculated) = w.post(&w.token, "calculate", None).await;
    assert_eq!(status, StatusCode::OK, "{calculated}");

    let relock_at = OffsetDateTime::now_utc() + Duration::seconds(2);
    reopen(&pool, &w, relock_at).await;
    let (status, open) = w.post(&w.token, "calculate", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{open}");
    assert_eq!(open["error"]["code"], "attendance_changed");

    w.relock(&pool, relock_at).await;
    let (status, recalculated) = w.post(&w.token, "calculate", None).await;
    assert_eq!(status, StatusCode::OK, "{recalculated}");
    let second = current_snapshot_ids(&pool).await;
    assert_eq!(second.len(), 1);
    assert_ne!(
        second, first,
        "the recalculation reads the close's new snapshot"
    );
    w.approve().await;
}

/// June reopened to record that Eve left at the end of May: the close taken when June is locked
/// again no longer holds her. The recalculation takes Dana's time from the new close, Eve leaves
/// the run as the roster retracts a leaver, and the run goes on to approval without her.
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
    w.approve().await;
}

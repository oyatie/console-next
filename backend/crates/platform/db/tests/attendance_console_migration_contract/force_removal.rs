// SPDX-License-Identifier: LicenseRef-Proprietary
//! Force removal of a tenant whose attendance was used: exceptions, a closed month and the
//! snapshot it froze all go before the employees they name.
use super::*;

#[sqlx::test(migrator = "super::MIGRATOR")]
async fn platform_force_removal_deletes_post_0188_attendance_rows_before_employee_roots(
    pool: PgPool,
) {
    let org = Uuid::new_v4();
    let seeded = seed_org(&pool, org, "force-attendance").await;
    sqlx::query("UPDATE organizations SET status = 'ARCHIVED' WHERE id = $1")
        .bind(org)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO attendance_exceptions \
         (org_id, code, kind, employee_id, branch_id, work_date, detail, created_by, idempotency_key, request_fingerprint) \
         VALUES ($1, 'AT-FORCE-1', 'LATE', $2, $3, DATE '2026-07-01', 'force removal contract', $4, 'force-remove-attendance-0001', $5)",
    )
    .bind(org)
    .bind(seeded.employee)
    .bind(seeded.branch)
    .bind(seeded.user)
    .bind(FINGERPRINT)
    .execute(&pool)
    .await
    .unwrap();

    // A closed month with the snapshot it froze: the snapshot names the close and the employee.
    let close: Uuid = sqlx::query_scalar(
        "WITH l AS (INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
           VALUES ($1, 'payroll', DATE '2026-07-01', DATE '2026-07-31', 'July close') RETURNING id) \
         INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id) \
         SELECT $1, DATE '2026-07-01', '{}'::jsonb, $2, id FROM l RETURNING id",
    )
    .bind(org)
    .bind(seeded.user)
    .fetch_one(&pool)
    .await
    .unwrap();
    let snapshot: Uuid = sqlx::query_scalar(
        "INSERT INTO attendance_close_snapshots (org_id, close_id, month, generation, rule_version, backfill, taken_by) \
         VALUES ($1, $2, DATE '2026-07-01', 1, 'ATTENDANCE_RECOGNITION_V2', false, $3) RETURNING id",
    )
    .bind(org)
    .bind(close)
    .bind(seeded.user)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO attendance_close_snapshot_days (org_id, snapshot_id, employee_id, work_date, day_kind, \
           scheduled_minutes, plain, night, overtime, overtime_night, holiday, holiday_night, holiday_overtime, \
           holiday_overtime_night, late_minutes, early_minutes, away_minutes, excess_open_minutes) \
         VALUES ($1, $2, $3, DATE '2026-07-01', 'WORK', 480, 480, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)",
    )
    .bind(org)
    .bind(snapshot)
    .bind(seeded.employee)
    .execute(&pool)
    .await
    .unwrap();

    let platform=sqlx::query_scalar::<_,Uuid>("INSERT INTO users(org_id,display_name,roles) VALUES('00000000-0000-0000-0000-00000000face','Erase attendance approver',ARRAY['SUPER_ADMIN']) RETURNING id").fetch_one(&pool).await.unwrap();
    governed_erase::due(&pool, org, platform).await;
    let mut command = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE console_platform_force_cmd")
        .execute(&mut *command)
        .await
        .unwrap();
    let removed: String = sqlx::query_scalar("SELECT platform_force_remove_organization_command($1, $2, '00000000000000000000000000000000', '0000000000000000', now())")
        .bind(org).bind(platform)
        .fetch_one(&mut *command)
        .await
        .unwrap();
    assert_eq!(removed, "removed");
    command.commit().await.unwrap();

    let rows: i64 =
        sqlx::query_scalar("SELECT count(*) FROM attendance_exceptions WHERE org_id = $1")
            .bind(org)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(rows, 0);
    let snapshots: i64 =
        sqlx::query_scalar("SELECT count(*) FROM attendance_close_snapshots WHERE org_id = $1")
            .bind(org)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(snapshots, 0);
}

// A replace keeps the function's owner and grants: whatever replaced it last, neither runtime
// role can call the direct-children step outside the force-removal command.
#[sqlx::test(migrator = "super::MIGRATOR")]
async fn the_direct_children_step_stays_uncallable_by_the_runtime_roles(pool: PgPool) {
    let callable: bool = sqlx::query_scalar(
        "SELECT has_function_privilege('console_rt', 'platform_force_remove_direct_org_children(uuid)', 'EXECUTE') \
            OR has_function_privilege('console_platform_force_cmd', 'platform_force_remove_direct_org_children(uuid)', 'EXECUTE')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(!callable);
}

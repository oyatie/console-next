// SPDX-License-Identifier: LicenseRef-Proprietary
//! A month closed again whose new snapshot no longer holds someone the run read it for: the
//! calculation goes on. A person no longer employed in the period leaves the run, as the roster
//! retracts a leaver; a person still employed is refused line by line until a close holds them.
use super::{closed_days, closed_month};
use crate::pay_group::{JUNE, member, single_group_run};
use crate::places::*;
use crate::seed::Fixture;
use console_payroll_adapter_postgres::lifecycle::{calculate_run_in_tx, submit_run_in_tx};
use sqlx::PgPool;
use uuid::Uuid;

struct Dropped {
    f: Fixture,
    kept: Uuid,
    dropped: Uuid,
    second: Uuid,
}

/// A closed June run of two members whose month was closed again, its new snapshot holding
/// only `kept`.
async fn closed_again_without_one(pool: &PgPool) -> Dropped {
    let (f, le, site) = single_group_run(pool, "REGULAR").await;
    let kept = member(pool, &f, "kept", (le, site)).await;
    let dropped = member(pool, &f, "dropped", (le, site)).await;
    let first = closed_month(pool, f.org, JUNE.0, JUNE.1).await;
    closed_days(pool, f.org, first, kept, JUNE).await;
    closed_days(pool, f.org, first, dropped, JUNE).await;
    assert_eq!(close(pool, &f).await, Ok(()));
    let actor = user(pool, f.org).await;
    let second: Uuid = sqlx::query_scalar(
        "WITH retired AS (UPDATE attendance_close_snapshots SET superseded_at = now() WHERE id = $1 \
           RETURNING org_id, close_id, month) \
         INSERT INTO attendance_close_snapshots (org_id, close_id, month, generation, rule_version, backfill, taken_by) \
         SELECT org_id, close_id, month, 2, 'ATTENDANCE_RECOGNITION_V2', false, $2 FROM retired RETURNING id",
    )
    .bind(first)
    .bind(actor)
    .fetch_one(pool)
    .await
    .unwrap();
    closed_days(pool, f.org, second, kept, JUNE).await;
    Dropped {
        f,
        kept,
        dropped,
        second,
    }
}

async fn calculate(pool: &PgPool, run: Uuid) -> Result<(), String> {
    let mut tx = pool.begin().await.unwrap();
    calculate_run_in_tx(&mut tx, run)
        .await
        .map_err(|e| format!("{e:?}"))?;
    tx.commit().await.unwrap();
    Ok(())
}

/// A line's status, blockers and the snapshots it reads.
async fn line(pool: &PgPool, run: Uuid, employee: Uuid) -> (String, serde_json::Value, Vec<Uuid>) {
    sqlx::query_as(
        "SELECT calculation_status, blockers, attendance_snapshot_ids FROM payroll_draft_lines \
         WHERE run_id = $1 AND employee_id = $2",
    )
    .bind(run)
    .bind(employee)
    .fetch_one(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_no_longer_employed_in_the_period_leaves_the_run(pool: PgPool) {
    let d = closed_again_without_one(&pool).await;
    // The correction the month was reopened for: they left at the end of May.
    sqlx::query(
        "UPDATE employees SET exit_on = DATE '2026-05-31', employment_status = 'EXITED' WHERE id = $1",
    )
    .bind(d.dropped)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    let (status, blockers, _) = line(&pool, d.f.run, d.dropped).await;
    assert_eq!((status.as_str(), blockers), ("VOID", serde_json::json!([])));
    assert_eq!(line(&pool, d.f.run, d.kept).await.2, vec![d.second]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_still_employed_is_refused_line_by_line_until_a_close_holds_them(pool: PgPool) {
    let d = closed_again_without_one(&pool).await;
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    let (status, blockers, _) = line(&pool, d.f.run, d.dropped).await;
    assert_eq!(status, "BLOCKED_LEGAL_GATE");
    assert!(
        blockers
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("ATTENDANCE_NOT_CLOSED")),
        "{blockers}"
    );
    assert_eq!(line(&pool, d.f.run, d.kept).await.2, vec![d.second]);
    let actor = user(&pool, d.f.org).await;
    let mut tx = pool.begin().await.unwrap();
    let refused = submit_run_in_tx(&mut tx, d.f.run, actor).await;
    drop(tx);
    assert!(
        format!("{refused:?}").contains("attendance_changed"),
        "{refused:?}"
    );
    // Their workplace's June is closed, and holds them: the next calculation takes it.
    let actor = user(&pool, d.f.org).await;
    let workplace_close: Uuid = sqlx::query_scalar(
        "WITH region AS (INSERT INTO regions (name, org_id) VALUES ('Region', $1) RETURNING id), \
         branch AS (INSERT INTO branches (region_id, name, org_id) SELECT id, 'Branch', $1 FROM region RETURNING id), \
         close AS (INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by) \
           SELECT $1, $2, id, '{}'::jsonb, $3 FROM branch RETURNING id) \
         INSERT INTO attendance_close_snapshots (org_id, close_id, month, generation, rule_version, backfill, taken_by) \
         SELECT $1, id, $2, 1, 'ATTENDANCE_RECOGNITION_V2', false, $3 FROM close RETURNING id",
    )
    .bind(d.f.org)
    .bind(JUNE.0)
    .bind(actor)
    .fetch_one(&pool)
    .await
    .unwrap();
    closed_days(&pool, d.f.org, workplace_close, d.dropped, JUNE).await;
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    let (_, blockers, snapshots) = line(&pool, d.f.run, d.dropped).await;
    assert!(
        !blockers
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("ATTENDANCE_NOT_CLOSED")),
        "{blockers}"
    );
    assert_eq!(snapshots, vec![workplace_close]);
}

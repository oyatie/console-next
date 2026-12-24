// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which days clocked after a close a run asks about: each once, and none that a record paid.
use crate::pay_group::{JUNE, member, single_group_run};
use crate::places::{group_run, materialise_for, user};
use console_attendance_application::overtime::LateClockRow;
use console_payroll_adapter_postgres::lifecycle::late_clocks::{since_in_tx, sync_in_tx};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Date;
use time::macros::date;
use uuid::Uuid;

const JULY: (Date, Date) = (date!(2026 - 07 - 01), date!(2026 - 07 - 31));

fn late(employee_id: Uuid, work_date: Date) -> LateClockRow {
    LateClockRow {
        employee_id,
        work_date,
        in_minutes: Some(540),
        out_minutes: Some(1080),
        owed: false,
    }
}

/// Asks and returns each question of the run: whose, its status and its days.
async fn asked(pool: &PgPool, run: Uuid, rows: &[LateClockRow]) -> Vec<(Uuid, String, Value)> {
    let mut tx = pool.begin().await.unwrap();
    sync_in_tx(&mut tx, run, rows).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query_as(
        "SELECT employee_id, status, jsonb_path_query_array(detail, '$.late_clock_days[*].work_date') \
         FROM payroll_run_exceptions WHERE run_id = $1 AND line_id IS NOT NULL ORDER BY created_at, employee_id",
    )
    .bind(run)
    .fetch_all(pool)
    .await
    .unwrap()
}

async fn confirm(pool: &PgPool, run: Uuid, actor: Uuid) {
    sqlx::query(
        "UPDATE payroll_run_exceptions SET status = 'CONFIRMED', resolved_by = $2, resolved_at = now() WHERE run_id = $1",
    )
    .bind(run)
    .bind(actor)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_clocked_after_the_close_is_asked_about_until_an_answer_or_a_record(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let person = member(&pool, &f, "late", (le, site)).await;
    materialise_for(&pool, &f, JUNE).await;
    let actor = user(&pool, f.org).await;
    let group: Uuid =
        sqlx::query_scalar("SELECT pay_group_id FROM payroll_draft_runs WHERE id = $1")
            .bind(f.run)
            .fetch_one(&pool)
            .await
            .unwrap();
    let (friday, monday) = (date!(2026 - 06 - 26), date!(2026 - 06 - 29));
    let rows = [late(person, friday), late(person, monday)];
    let question = |status: &str, days: Value| vec![(person, status.to_owned(), days)];
    let both = json!(["2026-06-26", "2026-06-29"]);
    assert_eq!(
        asked(&pool, f.run, &rows).await,
        question("OPEN", both.clone())
    );
    confirm(&pool, f.run, actor).await;
    assert_eq!(
        asked(&pool, f.run, &rows).await,
        question("CONFIRMED", both)
    );
    // One of them is not clocked late any more: what was confirmed is not what is there now.
    assert_eq!(
        asked(&pool, f.run, &rows[..1]).await,
        question("OPEN", json!(["2026-06-26"]))
    );
    confirm(&pool, f.run, actor).await;

    // The next run looks back to the first day of this one and asks for the day left.
    // `group_run` attributes every run to June, and a group has one regular run a month.
    sqlx::query("UPDATE payroll_draft_runs SET attribution_month = '2026-05-01' WHERE id = $1")
        .bind(f.run)
        .execute(&pool)
        .await
        .unwrap();
    let july = group_run(&pool, f.org, group, "REGULAR", JULY).await;
    materialise_for(&pool, &july, JULY).await;
    let next = july.run;
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(since_in_tx(&mut tx, next).await.unwrap(), Some(JUNE.0));
    drop(tx);
    let monday = question("OPEN", json!(["2026-06-29"]));
    assert_eq!(asked(&pool, next, &rows).await, monday);
    // Recorded since: the amount entered for the day may pay it twice, so a person looks again.
    confirm(&pool, next, actor).await;
    assert_eq!(
        asked(&pool, next, &rows[..1]).await,
        question("OPEN", json!([]))
    );
    confirm(&pool, next, actor).await;
    assert_eq!(
        asked(&pool, next, &rows[..1]).await,
        question("CONFIRMED", json!([]))
    );
}

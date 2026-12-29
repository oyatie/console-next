// SPDX-License-Identifier: LicenseRef-Proprietary
//! What finding the days without a record reads, in a database whose statistics know nothing yet,
//! as after a first import.
use super::*;
use console_payroll_adapter_postgres::lifecycle::{close_preflight_in_tx, withdraw_run_in_tx};

/// People paid by the hour who join the shop's three.
const MORE: i64 = 60;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn each_persons_days_are_read_for_them_alone(pool: PgPool) {
    let shop = shop(pool).await;
    shop.close_early().await;
    let from = month_from_now(1).replace_day(CUT + 1).unwrap();
    let to = month_from_now(2).replace_day(CUT).unwrap();
    shop.on(to + Duration::days(1)).await;
    let run = shop.run(from, to).await;
    shop.calculate(run, 0).await;
    // Everybody like the first person, and two years of closes before these.
    let copied = |table: &str, own: &str, of: &str| {
        format!(
            "INSERT INTO {table} SELECT (jsonb_populate_record(t, jsonb_build_object({own}))).* FROM {table} t, more WHERE t.{of} = '{}';",
            shop.w.people[0]
        )
    };
    let own = "'id',gen_random_uuid(),'employee_id',more.id";
    let mut sql = format!(
        "CREATE TEMP TABLE more ON COMMIT DROP AS SELECT gen_random_uuid() AS id FROM generate_series(1, {MORE}); \
         INSERT INTO attendance_close_snapshots (org_id, close_id, month, generation, rule_version, backfill, taken_by) \
           SELECT org_id, gen_random_uuid(), (month - n * interval '1 month')::date, 1, rule_version, false, taken_by \
           FROM attendance_close_snapshots, generate_series(3, 26) n WHERE month = '{}'; \
         UPDATE payroll_draft_runs SET status = 'SUBMITTED', submitted_by = '{}', submitted_at = now() WHERE id = '{run}';",
        month_from_now(1),
        shop.w.admin
    );
    sql += &copied(
        "employees",
        "'id',more.id,'employee_number',more.id,'source_key',more.id",
        "id",
    );
    sql += &copied("employment_assignments", own, "employee_id");
    sql += &copied("employee_contract_wages", own, "employee_id");
    sql += &copied(
        "attendance_close_snapshot_days",
        "'employee_id',more.id",
        "employee_id",
    );
    sql += &copied(
        "payroll_draft_lines",
        &format!("{own},'employee_source_key',more.id,'employer_assessment_month',NULL"),
        "employee_id",
    );
    attendance::seed(&shop.pool, sql).await;

    let mut tx = shop.org_tx().await;
    sqlx::raw_sql("SET LOCAL ROLE console_rt")
        .execute(tx.as_mut())
        .await
        .unwrap();
    close_preflight_in_tx(&mut tx, run).await.unwrap();
    let close = days_read(&mut tx).await;
    // Only what the check for new questions reads counts here, whatever it finds.
    let _ = withdraw_run_in_tx(&mut tx, run).await;
    let ask = days_read(&mut tx).await - close;
    tx.rollback().await.unwrap();
    let days = (3 + MORE) * ((to - from).whole_days() + 1);
    assert!(
        (days..6 * days).contains(&close) && (days..6 * days).contains(&ask),
        "{days} days: the close read {close}, the check {ask}"
    );
}

async fn days_read(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> i64 {
    sqlx::query_scalar(
        "SELECT seq_tup_read + COALESCE(idx_tup_fetch, 0) FROM pg_stat_xact_user_tables WHERE relname = 'attendance_close_snapshot_days'",
    )
    .fetch_one(tx.as_mut())
    .await
    .unwrap()
}

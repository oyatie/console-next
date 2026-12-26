// SPDX-License-Identifier: LicenseRef-Proprietary
use super::pay_group::{JUNE, member, single_group_run};
use super::places::{pay_group, user};
use console_payroll_adapter_postgres::lifecycle::calculate_run_in_tx;
use sqlx::PgPool;
use time::macros::date;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn clock_events_follow_the_pay_group_on_the_work_date(pool: PgPool) {
    use console_kernel_core::OrgId;
    use console_platform_db::{
        DbError, PERIOD_LOCKED, assert_employee_payroll_period_open, payroll_locks_by_day,
        with_org_conn,
    };
    use console_platform_test_support::runtime_role_pool;
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let employee = member(&pool, &f, "clocked", (le, site)).await;
    let group: Uuid = sqlx::query_scalar("SELECT pay_group_id FROM payroll_draft_runs WHERE id=$1")
        .bind(f.run)
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO period_locks (org_id,domain,pay_group_id,period_start,period_end,reason)
                 VALUES ($1,'payroll',$2,$3,$4,'Payroll freeze')",
    )
    .bind(f.org)
    .bind(group)
    .bind(JUNE.0)
    .bind(JUNE.1)
    .execute(&pool)
    .await
    .unwrap();
    let rt = runtime_role_pool(&pool).await;
    let now = OffsetDateTime::now_utc();
    // The number of locks over the day made up to these hours from now, and what the gate says.
    let check = |day, hours| {
        with_org_conn::<_, _, DbError>(&rt, OrgId::from_uuid(f.org), move |tx| {
            Box::pin(async move {
                let day_by = (employee, day, now + Duration::hours(hours));
                let locks = payroll_locks_by_day(tx, f.org, &[day_by]).await?;
                let gate = assert_employee_payroll_period_open(tx, f.org, employee, day).await;
                Ok((locks.len(), gate.err().and_then(|e| e.code)))
            })
        })
    };
    let locked = Some(PERIOD_LOCKED);
    assert_eq!(check(JUNE.0, 1).await.unwrap(), (1, locked));
    assert_eq!(check(JUNE.0, -1).await.unwrap(), (0, locked));
    let next = pay_group(&pool, f.org, le, super::pay_group::MONTHLY).await;
    sqlx::query("INSERT INTO employee_pay_group_assignments(org_id,employee_id,pay_group_id,effective_from,effective_to_exclusive)
                 VALUES ($1,$2,$3,'2026-06-01','2026-06-15'),($1,$2,$4,'2026-06-15',NULL)")
        .bind(f.org).bind(employee).bind(group).bind(next).execute(&pool).await.unwrap();
    assert_eq!(check(JUNE.0, 1).await.unwrap(), (1, locked));
    assert_eq!(check(JUNE.1, 1).await.unwrap(), (0, None));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn held_exceptions_follow_the_group_series_once_on_recalculation(pool: PgPool) {
    let (f, le, _) = single_group_run(&pool, "REGULAR").await;
    let group: Uuid = sqlx::query_scalar("SELECT pay_group_id FROM payroll_draft_runs WHERE id=$1")
        .bind(f.run)
        .fetch_one(&pool)
        .await
        .unwrap();
    let other = pay_group(&pool, f.org, le, super::pay_group::MONTHLY).await;
    let actor = user(&pool, f.org).await;
    let mut origin = None;
    for (pay_group, kind) in [(group, "REGULAR"), (group, "OFF_CYCLE"), (other, "REGULAR")] {
        let prior: Uuid = sqlx::query_scalar("INSERT INTO payroll_draft_runs(org_id,pay_group_id,kind,attribution_month,pay_date,
            period_start,period_end,variable_period_start,variable_period_end,source_label)
            VALUES($1,$2,$3,'2026-05-01','2026-05-31','2026-05-01','2026-05-31','2026-05-01','2026-05-31',gen_random_uuid()::text) RETURNING id")
            .bind(f.org).bind(pay_group).bind(kind).fetch_one(&pool).await.unwrap();
        sqlx::query("INSERT INTO payroll_run_exceptions(org_id,run_id,employee_display_name,kind,severity,summary_ko,status,
             resolved_by,resolved_at,resolved_reason) SELECT $1,$2,'Member','RETRO_ADJUSTMENT','warn','amount pending','HELD',$3,now(),'next payroll' FROM generate_series(1,2)")
            .bind(f.org).bind(prior).bind(actor).execute(&pool).await.unwrap();
        if pay_group == group && kind == "REGULAR" {
            origin = Some(prior);
        }
    }
    sqlx::query("UPDATE payroll_draft_runs SET status='ATTENDANCE_CLOSED' WHERE id=$1")
        .bind(f.run)
        .execute(&pool)
        .await
        .unwrap();
    for expected in [2, 0] {
        let mut tx = pool.begin().await.unwrap();
        let result = calculate_run_in_tx(&mut tx, f.run).await.unwrap();
        assert_eq!(result.exceptions_created, expected);
        tx.commit().await.unwrap();
    }
    let carried: Vec<(Uuid,Uuid)> = sqlx::query_as("SELECT carried_from_run_id,(detail->>'carried_from_exception_id')::uuid FROM payroll_run_exceptions WHERE run_id=$1 AND status='OPEN'")
        .bind(f.run).fetch_all(&pool).await.unwrap();
    assert_eq!(carried.len(), 2);
    assert!(carried.iter().all(|(parent, _)| Some(*parent) == origin));
    assert_ne!(carried[0].1, carried[1].1);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn june_pension_uses_the_june_cap_when_the_company_pays_in_july(pool: PgPool) {
    use super::seed::{attendance_row, materialise, seed_import};
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    member(&pool, &f, "member", (le, site)).await;
    seed_import(
        &pool,
        f.org,
        "APPLIED",
        "CANDIDATE",
        JUNE,
        "member",
        attendance_row(),
    )
    .await;
    let payroll = serde_json::json!({
        "source_key": "member",
        "payroll": {
            "monthly_gross_pay_won": 10_000_000,
            "nts_tax_row": {"table_version":"fixture","monthly_income_tax_won":100_000,"local_income_tax_won":10_000}
        }
    });
    sqlx::query("INSERT INTO data_import_rows(org_id,run_id,source_sheet,source_row,source_key,row_status,raw_row,canonical_row)
                 SELECT org_id,run_id,'payroll',2,'payroll-member','CANDIDATE',raw_row,$2 FROM data_import_rows WHERE org_id=$1")
        .bind(f.org).bind(payroll).execute(&pool).await.unwrap();
    materialise(&pool, &f).await;
    sqlx::query("UPDATE payroll_draft_lines SET gross_pay_source_present=true, nts_tax_row_status='VERIFIED_SOURCE_ROW' WHERE run_id=$1")
        .bind(f.run).execute(&pool).await.unwrap();
    sqlx::query("UPDATE payroll_draft_runs SET status='ATTENDANCE_CLOSED', pay_date='2026-07-01' WHERE id=$1")
        .bind(f.run).execute(&pool).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    assert_eq!(
        calculate_run_in_tx(&mut tx, f.run)
            .await
            .unwrap()
            .calculated_lines,
        1
    );
    let pension: i64 = sqlx::query_scalar(
        "SELECT (d->>'amount_won')::bigint FROM payroll_line_calculations,
        jsonb_array_elements(deductions) d WHERE run_id=$1 AND d->>'code'='NATIONAL_PENSION'",
    )
    .bind(f.run)
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(pension, 302_570);
    let citations =
        console_payroll_adapter_postgres::payslip_draft::statutory_citations_for_assessment_in_tx(
            &mut tx,
            time::macros::date!(2026 - 07 - 01),
            time::macros::date!(2026 - 06 - 30),
        )
        .await
        .unwrap();
    let band = citations
        .iter()
        .find(|row| row.code == "PENSION_STANDARD_INCOME_BAND")
        .unwrap();
    assert_eq!(band.cap_won, Some(6_370_000));
}

/// A run paid in arrears judges its lock over the attendance period, not the pay period: the
/// check names the days no lock covers, and a lock over exactly those days passes it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_lock_check_names_the_attendance_days_no_lock_covers(pool: PgPool) {
    let (f, _, _) = single_group_run(&pool, "REGULAR").await;
    sqlx::query(
        "UPDATE payroll_draft_runs SET variable_period_start = '2026-05-16', variable_period_end = '2026-06-15' \
         WHERE id = $1",
    )
    .bind(f.run)
    .execute(&pool)
    .await
    .unwrap();
    let lock = |(start, end): (&str, &str)| {
        sqlx::query(
            "INSERT INTO period_locks (org_id,domain,period_start,period_end,reason) \
             VALUES ($1,'payroll',$2::date,$3::date,'Payroll freeze')",
        )
        .bind(f.org)
        .bind(start.to_owned())
        .bind(end.to_owned())
        .execute(&pool)
    };
    let check = || async {
        let verdict = super::places::preflight(&pool, &f).await;
        let c = verdict
            .checks
            .into_iter()
            .find(|c| c.key == "period_lock")
            .unwrap();
        (c.ok, c.note)
    };
    // The pay period's own lock leaves the attendance period's May days uncovered.
    lock(("2026-06-01", "2026-06-30")).await.unwrap();
    assert_eq!(
        check().await,
        (
            false,
            Some("period_uncovered:2026-05-16:2026-05-31".to_owned())
        )
    );
    // A lock inside them leaves two runs of days, each named.
    lock(("2026-05-20", "2026-05-25")).await.unwrap();
    assert_eq!(
        check().await,
        (
            false,
            Some("period_uncovered:2026-05-16:2026-05-19:2026-05-26:2026-05-31".to_owned())
        )
    );
    lock(("2026-05-16", "2026-05-19")).await.unwrap();
    lock(("2026-05-26", "2026-05-31")).await.unwrap();
    assert_eq!(check().await, (true, None));
}

/// A pay-group close that locks the attendance days no lock covers locks each run of them, never
/// over a lock already inside the period.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_close_locks_each_run_of_days_no_lock_covers(pool: PgPool) {
    let (f, le, site) = single_group_run(&pool, "REGULAR").await;
    let person = member(&pool, &f, "emp-1", (le, site)).await;
    sqlx::query(
        "UPDATE payroll_draft_runs SET variable_period_start = '2026-05-16', variable_period_end = '2026-06-15' \
         WHERE id = $1",
    )
    .bind(f.run)
    .execute(&pool)
    .await
    .unwrap();
    let actor = user(&pool, f.org).await;
    // Workplace closes of May and June, which make no lock, holding the attendance period.
    for (month, from, to) in [
        (
            date!(2026 - 05 - 01),
            date!(2026 - 05 - 16),
            date!(2026 - 05 - 31),
        ),
        (JUNE.0, JUNE.0, date!(2026 - 06 - 15)),
    ] {
        sqlx::query(
            "WITH region AS (INSERT INTO regions (name, org_id) VALUES ('Region ' || $2::text, $1) RETURNING id), \
             branch AS (INSERT INTO branches (region_id, name, org_id) SELECT id, 'Branch', $1 FROM region RETURNING id), \
             close AS (INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by) \
               SELECT $1, $2, id, '{}'::jsonb, $3 FROM branch RETURNING id), \
             snapshot AS (INSERT INTO attendance_close_snapshots (org_id, close_id, month, generation, rule_version, backfill, taken_by) \
               SELECT $1, id, $2, 1, 'ATTENDANCE_RECOGNITION_V2', false, $3 FROM close RETURNING id) \
             INSERT INTO attendance_close_snapshot_days (org_id, snapshot_id, employee_id, work_date, day_kind, \
               scheduled_minutes, plain, night, overtime, overtime_night, holiday, holiday_night, holiday_overtime, \
               holiday_overtime_night, late_minutes, early_minutes, away_minutes, excess_open_minutes) \
             SELECT $1, snapshot.id, $4, d::date, 'REST_DAY', 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0 \
             FROM snapshot CROSS JOIN generate_series($5::date, $6::date, interval '1 day') d",
        )
        .bind(f.org)
        .bind(month)
        .bind(actor)
        .bind(person)
        .bind(from)
        .bind(to)
        .execute(&pool)
        .await
        .unwrap();
    }
    sqlx::query(
        "INSERT INTO period_locks (org_id,domain,period_start,period_end,reason) \
         VALUES ($1,'payroll','2026-05-20','2026-05-25','Payroll freeze')",
    )
    .bind(f.org)
    .execute(&pool)
    .await
    .unwrap();
    assert_eq!(super::places::close(&pool, &f).await, Ok(()));
    let made: Vec<(Date, Date)> = sqlx::query_as(
        "SELECT period_start, period_end FROM period_locks \
         WHERE org_id = $1 AND pay_group_id IS NOT NULL ORDER BY period_start",
    )
    .bind(f.org)
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        made,
        vec![
            (date!(2026 - 05 - 16), date!(2026 - 05 - 19)),
            (date!(2026 - 05 - 26), date!(2026 - 06 - 15)),
        ]
    );
}

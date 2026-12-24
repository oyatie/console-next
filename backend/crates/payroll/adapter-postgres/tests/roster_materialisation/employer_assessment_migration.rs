// SPDX-License-Identifier: LicenseRef-Proprietary
//! Employer premiums declared under the month a run is named after move to the month its work
//! was done in, so that the next month can be declared.
use super::places::*;
use super::seed::*;
use console_platform_test_support::MIGRATOR;
use sqlx::{PgPool, migrate::Migrator};
use std::borrow::Cow;
use uuid::Uuid;

/// The migration under test; move it with that file if it is renamed.
const HELD_BY_MONTH_WORKED: i64 = 20261224043000000;

const BASE: &str = r#"{"start_day":"FIRST","month_offset":-1}"#;

/// A line at `place`, as the previous binary wrote it, with a premium declared under `held`.
async fn previous_line(
    pool: &PgPool,
    f: &Fixture,
    (run, employee): (Uuid, Uuid),
    (le, site): (Uuid, Uuid),
    held: Option<&str>,
) {
    sqlx::query("INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company,legal_entity_id,workplace_id,employer_assessment_month,employer_assessment_entity_id,employer_assessment_workplace_id) VALUES ($1,$2,$3,'arrears','Arrears','Company',$4,$5,$6::date,CASE WHEN $6 IS NOT NULL THEN $4 END,CASE WHEN $6 IS NOT NULL THEN $5 END)")
        .bind(f.org).bind(run).bind(employee).bind(le).bind(site).bind(held).execute(pool).await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn premiums_held_a_month_late_move_to_the_month_worked(pool: PgPool) {
    let before = Migrator {
        migrations: Cow::Owned(
            MIGRATOR
                .iter()
                .filter(|m| m.version < HELD_BY_MONTH_WORKED)
                .cloned()
                .collect(),
        ),
        ..Migrator::DEFAULT
    };
    before.run(&pool).await.unwrap();
    let f = seed_org_and_run(&pool).await;
    let le = entity(&pool, f.org).await;
    let site = workplace(&pool, f.org, le).await;
    let person = active(&pool, f.org, "arrears", None).await;
    // The last day of the work, the month the run is named after, whether a premium was declared
    // on it, and the month held after.
    let runs = [
        // Consecutive months paid a month late.
        ("2026-06-30", "2026-07-01", true, Some("2026-06-01")),
        ("2026-07-31", "2026-08-01", true, Some("2026-07-01")),
        // A month held rightly keeps its run; another run of the same work gives way.
        ("2026-09-30", "2026-09-01", true, Some("2026-09-01")),
        ("2026-09-30", "2026-10-01", true, None),
        ("2026-10-31", "2026-11-01", false, None),
        // Two runs of the same work, both held late: the first keeps it.
        ("2026-11-30", "2026-12-01", true, Some("2026-11-01")),
        ("2026-11-30", "2027-01-01", true, None),
    ];
    for (end, named, declared, _) in runs {
        let group = pay_group(&pool, f.org, le, BASE).await;
        let run: Uuid = sqlx::query_scalar("INSERT INTO payroll_draft_runs (org_id,pay_group_id,kind,attribution_month,pay_date,period_start,period_end,variable_period_start,variable_period_end,source_label) SELECT $1,$2,'REGULAR',$3::date,$3::date,start,$4::date,start,$4::date,gen_random_uuid()::text FROM (SELECT date_trunc('month',$4::date)::date AS start) base RETURNING id")
            .bind(f.org).bind(group).bind(named).bind(end).fetch_one(&pool).await.unwrap();
        previous_line(
            &pool,
            &f,
            (run, person),
            (le, site),
            declared.then_some(named),
        )
        .await;
    }
    MIGRATOR.run(&pool).await.unwrap();
    let held: Vec<(String, String, Option<String>)> = sqlx::query_as("SELECT r.period_end::text,r.attribution_month::text,l.employer_assessment_month::text FROM payroll_draft_lines l JOIN payroll_draft_runs r ON r.id=l.run_id ORDER BY r.created_at")
        .fetch_all(&pool).await.unwrap();
    assert_eq!(
        held,
        runs.map(|(end, named, _, month)| (end.into(), named.into(), month.map(Into::into)))
    );
}

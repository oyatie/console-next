// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the dates on file take from the month's premiums, without a question.
use super::overtime_question_open::{Desk, pay};
use super::pension_not_insured::{calculate, dates, pension, question};
use console_payroll_adapter_postgres::exports::LedgerDeductions;
use console_payroll_adapter_postgres::lifecycle::wage_sources::ExpectedRegister;
use sqlx::PgPool;
use uuid::Uuid;

pub const PAY: i64 = 3_200_000;

/// Why the run takes no premium of this kind from the desk's person, if a date says so.
async fn because(desk: &Desk, run: Uuid, code: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT d->>'none_because' FROM payroll_current_line_calculations c, jsonb_array_elements(c.deductions) d \
         WHERE c.run_id = $1 AND d->>'code' = $2",
    )
    .bind(run)
    .bind(code)
    .fetch_one(&desk.owner)
    .await
    .unwrap()
}

/// The month of the 60th birthday is the last one insured. From the next one on only a base above 0, by which somebody
/// goes on of their own will, takes a pension: 4.75 percent of 3,200,000 won, rated on the pay without one.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nothing_is_taken_for_the_pension_after_sixty(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    for (revision, (born, base, taken)) in (0..).zip([
        ("1966-05-31", None, 0),
        ("1966-05-31", Some(0), 0),
        ("1966-05-31", Some(PAY), 152_000),
        ("1966-06-01", None, 152_000),
    ]) {
        dates(&pool, desk.employee, Some(born), None).await;
        calculate(&desk, run, revision, base).await;
        assert_eq!(pension(&desk, run).await, taken, "{born} {base:?}");
        let said = because(&desk, run, "NATIONAL_PENSION").await;
        assert_eq!(said.as_deref(), (taken == 0).then_some("OVER_60"));
        assert!(question(&desk, run).await.is_none());
    }
}

/// Hired after the 1st, or over 60, nobody is asked why the pay states a base of 0, and the line shows it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nobody_asks_what_a_date_on_file_says(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    for (revision, (born, hired, said)) in (0..).zip([
        ("1966-05-31", "2025-01-01", Some("OVER_60")),
        ("1966-06-01", "2025-01-01", None),
        ("1966-06-01", "2026-06-02", Some("NEXT_MONTH")),
        ("1966-06-01", "2026-06-01", None),
    ]) {
        dates(&pool, desk.employee, Some(born), Some(hired)).await;
        calculate(&desk, run, revision, Some(0)).await;
        assert_eq!(
            question(&desk, run).await.is_none(),
            said.is_some(),
            "{born} {hired}"
        );
        let because = because(&desk, run, "NATIONAL_PENSION").await;
        assert_eq!(because.as_deref(), said, "{born} {hired}");
    }
}

/// June's pension, health, long-term care and employment insurance on 3,200,000 won: 4.75, 3.595 percent, 13.14 percent
/// of the health premium and 0.9 percent, each cut to 10 won.
pub const OWED: [i64; 4] = [152_000, 115_040, 15_110, 28_800];
const CODES: [&str; 4] = [
    "NATIONAL_PENSION",
    "HEALTH_INSURANCE",
    "LONG_TERM_CARE",
    "EMPLOYMENT_INSURANCE",
];

/// What the run takes from the desk's person of each premium, and why nothing of the pension and of the other two.
pub async fn taken(desk: &Desk, run: Uuid) -> ([i64; 4], Option<String>, Option<String>) {
    let mut taken = [0; 4];
    for (won, code) in taken.iter_mut().zip(CODES) {
        *won = sqlx::query_scalar(
            "SELECT (d->>'amount_won')::bigint FROM payroll_current_line_calculations c, jsonb_array_elements(c.deductions) d \
             WHERE c.run_id = $1 AND d->>'code' = $2",
        )
        .bind(run)
        .bind(code)
        .fetch_one(&desk.owner)
        .await
        .unwrap();
    }
    let care = because(desk, run, CODES[2]).await;
    assert_eq!(because(desk, run, CODES[1]).await, care);
    assert_eq!(because(desk, run, CODES[3]).await, None);
    (taken, because(desk, run, CODES[0]).await, care)
}

pub async fn left(desk: &Desk, last_day: Option<&str>) {
    sqlx::query("UPDATE employees SET exit_on = $2::text::date WHERE id = $1")
        .bind(desk.employee)
        .bind(last_day)
        .execute(&desk.owner)
        .await
        .unwrap();
}

/// The legal entity whose pay group the run is of.
async fn employer(desk: &Desk, run: Uuid) -> Uuid {
    sqlx::query_scalar(
        "SELECT g.legal_entity_id FROM payroll_draft_runs r JOIN pay_groups g ON g.id = r.pay_group_id WHERE r.id = $1",
    )
    .bind(run)
    .fetch_one(&desk.owner)
    .await
    .unwrap()
}

/// Records whom the desk's person worked for, in place of what was recorded; the last day named is the first one gone.
async fn employed(desk: &Desk, spans: &[(Uuid, &str, Option<&str>)]) {
    sqlx::query("UPDATE employment_assignments SET superseded_at = now() WHERE employee_id = $1 AND superseded_at IS NULL")
        .bind(desk.employee)
        .execute(&desk.owner)
        .await
        .unwrap();
    for (entity, from, to) in spans {
        sqlx::query(
            "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, valid_from, valid_to, cause, command_id) \
             SELECT org_id, id, $2, $3::text::date, $4::text::date, 'MIGRATION', gen_random_uuid() FROM employees WHERE id = $1",
        )
        .bind(desk.employee)
        .bind(entity)
        .bind(from)
        .bind(to)
        .execute(&desk.owner)
        .await
        .unwrap();
    }
}

/// A month's premiums are owed by who employed somebody on its first day, through the month they leave in. Hired on the
/// 1st and gone before the 30th, they owe no pension for it (National Pension Act art. 17(1)1). Employment insurance is
/// a rate on the pay itself, always.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_month_is_owed_from_its_first_day_on(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    // Paid in July and named after it, the run is still about June.
    sqlx::query("UPDATE payroll_draft_runs SET attribution_month = '2026-07-01', pay_date = '2026-07-10' WHERE id = $1")
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    let ei = OWED[3];
    let short = [0, OWED[1], OWED[2], ei];
    for (revision, (hired, last_day, taken_for, pension, health)) in (0..).zip([
        (
            "2026-06-02",
            None,
            [0, 0, 0, ei],
            Some("NEXT_MONTH"),
            Some("NEXT_MONTH"),
        ),
        (
            "2026-06-30",
            None,
            [0, 0, 0, ei],
            Some("NEXT_MONTH"),
            Some("NEXT_MONTH"),
        ),
        ("2026-06-01", None, OWED, None, None),
        ("2026-06-01", Some("2026-06-30"), OWED, None, None),
        (
            "2026-06-01",
            Some("2026-06-29"),
            short,
            Some("UNDER_A_MONTH"),
            None,
        ),
        ("2026-05-31", Some("2026-06-01"), OWED, None, None),
        ("2025-01-01", Some("2026-06-15"), OWED, None, None),
        (
            "2025-01-01",
            Some("2026-05-31"),
            [0, 0, 0, ei],
            Some("LEFT"),
            Some("LEFT"),
        ),
    ]) {
        dates(&pool, desk.employee, None, Some(hired)).await;
        left(&desk, last_day).await;
        calculate(&desk, run, revision, None).await;
        let because = |reason: Option<&str>| reason.map(str::to_owned);
        assert_eq!(
            taken(&desk, run).await,
            (taken_for, because(pension), because(health)),
            "{hired} {last_day:?}"
        );
    }
    // Over 60 and going on: the base insures them, from the next month on like anybody else.
    left(&desk, None).await;
    dates(&pool, desk.employee, Some("1960-01-01"), Some("2026-06-15")).await;
    calculate(&desk, run, 8, Some(PAY)).await;
    assert_eq!(
        because(&desk, run, CODES[0]).await.as_deref(),
        Some("NEXT_MONTH")
    );
}

/// Gone on 10 June and hired again on the 20th by the same employer: it employed them on the 1st, and June is owed. Gone
/// on 31 May, June is not.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hired_again_in_the_month_they_left_somebody_owes_it(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    let company = employer(&desk, run).await;
    dates(&pool, desk.employee, None, Some("2026-06-20")).await;
    for (revision, (gone, all)) in (0..).zip([("2026-06-11", true), ("2026-06-01", false)]) {
        employed(
            &desk,
            &[
                (company, "2025-01-01", Some(gone)),
                (company, "2026-06-20", None),
            ],
        )
        .await;
        calculate(&desk, run, revision, None).await;
        let (won, _, because) = taken(&desk, run).await;
        assert_eq!(won == OWED, all, "{gone}: {won:?}");
        assert_eq!(because.as_deref(), (!all).then_some("NEXT_MONTH"));
    }
}

/// Moved to another company of the group on 15 June: the first one takes June, the second one nothing before July.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_move_within_the_group_leaves_the_month_to_the_first_company(pool: PgPool) {
    let (desk, first) = Desk::new(&pool).await;
    let second = desk.elsewhere(first).await;
    let (from, to) = (employer(&desk, first).await, employer(&desk, second).await);
    employed(
        &desk,
        &[
            (from, "2025-01-01", Some("2026-06-15")),
            (to, "2026-06-15", None),
        ],
    )
    .await;
    for run in [second, first] {
        calculate(&desk, run, 0, None).await;
    }
    let elsewhere = Some("OTHER_EMPLOYER".to_owned());
    assert_eq!(taken(&desk, first).await, (OWED, None, None));
    assert_eq!(
        taken(&desk, second).await,
        ([0, 0, 0, OWED[3]], elsewhere.clone(), elsewhere)
    );
}

/// A hire date corrected from the 15th to the 1st takes the month's premiums with the next calculation, and back again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corrected_hire_date_decides_anew(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    let company = employer(&desk, run).await;
    for (revision, hired) in (0..).zip(["2026-06-15", "2026-06-01", "2026-06-15"]) {
        dates(&pool, desk.employee, None, Some(hired)).await;
        employed(&desk, &[(company, hired, None)]).await;
        calculate(&desk, run, revision, None).await;
        assert_eq!(
            taken(&desk, run).await.0 == OWED,
            hired == "2026-06-01",
            "{hired}"
        );
    }
}

/// Somebody may ask to pay the pension of the month they start in. A register that takes it, and no health premium,
/// says that they did.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_register_may_take_the_first_months_pension(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    dates(&pool, desk.employee, None, Some("2026-06-15")).await;
    let mut row = pay(desk.employee, 0, 0, false);
    // Pension and employment insurance, and the income taxes of the row.
    let deductions_won = 152_000 + 28_800 + 74_350 + 7_430;
    row.payroll.expected_register = Some(ExpectedRegister {
        gross_won: PAY,
        deductions_won,
        net_won: PAY - deductions_won,
        deductions: Some(LedgerDeductions {
            national_pension_won: 152_000,
            employment_insurance_won: 28_800,
            income_tax_won: 74_350,
            local_income_tax_won: 7_430,
            ..LedgerDeductions::default()
        }),
    });
    desk.record(run, row).await;
    desk.calculate(run).await;
    let next = Some("NEXT_MONTH".to_owned());
    assert_eq!(
        taken(&desk, run).await,
        ([152_000, 0, 0, 28_800], None, next)
    );
}

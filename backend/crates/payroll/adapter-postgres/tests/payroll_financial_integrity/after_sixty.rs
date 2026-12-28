// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whoever is over 60 owes no pension. Where they go on of their own will the run takes the whole premium, which no
//! employer shares.
use super::overtime_question_open::{Desk, pay};
use super::pension_not_insured::{calculate, dates, question};
use super::premiums_by_date::{OWED, PAY, employed, employer, taken};
use console_payroll_adapter_postgres::exports::LedgerDeductions;
use console_payroll_adapter_postgres::lifecycle::wage_sources::ExpectedRegister;
use sqlx::PgPool;
use uuid::Uuid;

/// 9.5 percent of 3,200,000 won, worked out by hand.
const WHOLE: i64 = 304_000;

/// What the run takes for the pension, why nothing, and the open question's amount.
async fn asked(desk: &Desk, run: Uuid) -> (i64, Option<String>, Option<i64>) {
    let (won, because, _) = taken(desk, run).await;
    let amount = sqlx::query_scalar(
        "SELECT (detail->>'continues_won')::bigint FROM payroll_run_exceptions \
         WHERE run_id = $1 AND status = 'OPEN' AND detail->'pension_not_insured' = 'true'",
    )
    .bind(run)
    .fetch_optional(&desk.owner)
    .await
    .unwrap()
    .flatten();
    (won[0], because, amount)
}

fn nothing(amount: Option<i64>) -> (i64, Option<String>, Option<i64>) {
    (0, Some("OVER_60".to_owned()), amount)
}

/// The month of the 60th birthday is the last one insured. From the next one on nothing is taken and nobody is asked,
/// unless the pay states a base: only an insured person has one, so the run asks with the amount.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_sixty_only_a_stated_base_raises_a_question(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    for (revision, (born, base, expected)) in (0..).zip([
        ("1966-06-01", None, (OWED[0], None, None)),
        ("1966-05-31", None, nothing(None)),
        ("1966-05-31", Some(PAY), nothing(Some(WHOLE))),
        ("1966-05-31", Some(0), nothing(None)),
        ("1966-05-31", Some(3_000_000), nothing(Some(285_000))),
    ]) {
        dates(&pool, desk.employee, Some(born), None).await;
        calculate(&desk, run, revision, base).await;
        assert_eq!(asked(&desk, run).await, expected, "{born} {base:?}");
    }
    let (id, ..) = question(&desk, run).await.unwrap();
    for (action, reason) in [("CONFIRM", "OVER_60"), ("HOLD", "Later")] {
        let refused = desk.resolve(run, id, action, reason).await.unwrap_err();
        assert!(refused.contains("whether they go on"), "{refused}");
    }
    assert!(desk.submit(run).await.is_err());

    // Hired in the month, they owe nothing for it whatever the base says.
    dates(&pool, desk.employee, None, Some("2026-06-15")).await;
    calculate(&desk, run, 5, Some(PAY)).await;
    assert_eq!(asked(&desk, run).await, nothing(None));
}

/// Said once, it holds for the runs after it, until they say otherwise or are hired again. What they said of the month
/// they started in, before they were 60, is no such word.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn going_on_is_said_once_and_costs_the_whole_premium(pool: PgPool) {
    let (desk, june) = Desk::new(&pool).await;
    dates(&pool, desk.employee, Some("1966-06-30"), Some("2026-06-15")).await;
    assert_eq!(desk.wish(june, desk.employee, true).await, Ok(()));
    calculate(&desk, june, 0, None).await;
    assert_eq!(asked(&desk, june).await, (OWED[0], None, None));

    let july = desk.next(june, desk.employee).await;
    calculate(&desk, july, 0, None).await;
    assert_eq!(asked(&desk, july).await, nothing(None));
    calculate(&desk, july, 1, Some(PAY)).await;
    assert_eq!(asked(&desk, july).await, nothing(Some(WHOLE)));
    let goes_on = (WHOLE, None, None);
    for (revision, wished) in (2..).zip([true, false, true]) {
        let expected = if wished {
            goes_on.clone()
        } else {
            nothing(None)
        };
        assert_eq!(desk.wish(july, desk.employee, wished).await, Ok(()));
        calculate(&desk, july, revision, Some(PAY)).await;
        assert_eq!(asked(&desk, july).await, expected);
    }
    // Health and long-term care insurance go on like anybody's.
    let [_, health, care, ei] = OWED;
    assert_eq!(taken(&desk, july).await.0, [WHOLE, health, care, ei]);

    let august = desk.next(july, desk.employee).await;
    calculate(&desk, august, 0, None).await;
    assert_eq!(asked(&desk, august).await, goes_on);
    let company = employer(&desk, august).await;
    employed(&desk, &[(company, "2026-08-01", None)]).await;
    dates(&pool, desk.employee, None, Some("2026-08-01")).await;
    calculate(&desk, august, 1, None).await;
    assert_eq!(asked(&desk, august).await, nothing(None));
}

/// One can apply for it until 65, so a yes ends with the month of the 65th birthday and is asked for once more, whatever
/// the pay states. A no stays a no.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_yes_is_asked_for_again_after_sixty_five(pool: PgPool) {
    let (desk, june) = Desk::new(&pool).await;
    dates(&pool, desk.employee, Some("1961-06-30"), Some("2025-01-01")).await;
    let (goes_on, stopped) = ((WHOLE, None, None), nothing(None));
    let july = desk.next(june, desk.employee).await;
    let august = desk.next(july, desk.employee).await;
    for (revision, (in_june, asks)) in (0..).zip([(false, None), (true, Some(WHOLE))]) {
        assert_eq!(desk.wish(june, desk.employee, in_june).await, Ok(()));
        calculate(&desk, june, revision, None).await;
        let june_takes = if in_june { &goes_on } else { &stopped };
        assert_eq!(&asked(&desk, june).await, june_takes);
        calculate(&desk, july, revision, None).await;
        assert_eq!(asked(&desk, july).await, nothing(asks));
    }
    let over_65: bool = sqlx::query_scalar(
        "SELECT (detail->>'over_65')::boolean FROM payroll_run_exceptions WHERE run_id = $1 AND status = 'OPEN'",
    )
    .bind(july)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(over_65);
    assert_eq!(desk.wish(july, desk.employee, true).await, Ok(()));
    calculate(&desk, july, 2, None).await;
    assert_eq!(asked(&desk, july).await, goes_on);
    calculate(&desk, august, 0, None).await;
    assert_eq!(asked(&desk, august).await, goes_on);
}

/// A register that takes the whole pension says that they go on, one that takes none that they do not. Half of it is
/// not what they owe, and holds the line back.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_register_answers_for_somebody_over_sixty(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    dates(&pool, desk.employee, Some("1960-01-01"), Some("2025-01-01")).await;
    let [half, health, care, ei] = OWED;
    for (revision, pension) in (0..).zip([WHOLE, 0, half]) {
        let mut row = pay(desk.employee, revision, 0, false);
        let split = LedgerDeductions {
            national_pension_won: pension,
            health_insurance_won: health,
            long_term_care_won: care,
            employment_insurance_won: ei,
            income_tax_won: 74_350,
            local_income_tax_won: 7_430,
            ..LedgerDeductions::default()
        };
        let deductions_won = pension + health + care + ei + 74_350 + 7_430;
        row.payroll.expected_register = Some(ExpectedRegister {
            gross_won: PAY,
            deductions_won,
            net_won: PAY - deductions_won,
            deductions: Some(split),
        });
        desk.record(run, row).await;
        desk.calculate(run).await;
        if pension == half {
            let blocked: bool = sqlx::query_scalar(
                "SELECT blockers::text LIKE '%REGISTER%' FROM payroll_draft_lines WHERE run_id = $1",
            )
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
            assert!(blocked);
        } else {
            let because = (pension == 0).then(|| "OVER_60".to_owned());
            assert_eq!(asked(&desk, run).await, (pension, because, None));
        }
    }
}

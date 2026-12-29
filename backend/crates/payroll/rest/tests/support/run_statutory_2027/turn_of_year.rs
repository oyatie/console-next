// SPDX-License-Identifier: LicenseRef-Proprietary
//! Wages worked in one year and paid in the next: the month the base period ends in decides the
//! premiums and the year they are counted in; the pay date decides the tax table alone.
use super::*;
use console_payroll_adapter_postgres::lifecycle::LifecycleError;
use console_payroll_adapter_postgres::retro::create_retro_adjustment_in_tx;
use console_payroll_domain::pay_groups::{PeriodRule, PeriodStart};

#[path = "turn_of_year/decided.rs"]
mod decided;
#[path = "turn_of_year/late.rs"]
mod late;
#[path = "turn_of_year/moved.rs"]
mod moved;
#[path = "turn_of_year/shop.rs"]
mod shop;
#[path = "turn_of_year/ungrouped.rs"]
mod ungrouped;
#[path = "turn_of_year/waiting.rs"]
mod waiting;
use shop::shop;

const DECEMBER: Date = date!(2026 - 12 - 01);
const JANUARY: Date = date!(2027 - 01 - 01);
const FEBRUARY: Date = date!(2027 - 02 - 01);
const LAST_MONTH: PeriodRule = PeriodRule {
    start_day: PeriodStart::First,
    month_offset: -1,
};
const THIS_MONTH: PeriodRule = PeriodRule {
    start_day: PeriodStart::First,
    month_offset: 0,
};
/// From the sixteenth to the fifteenth.
const fn sixteenth(month_offset: i8) -> PeriodRule {
    PeriodRule {
        start_day: PeriodStart::Day(16),
        month_offset,
    }
}

/// Every line's premiums, whether they rest on rates not settled yet, and the employer's month.
fn premiums(detail: &Value) -> Vec<(i64, i64, bool, String)> {
    let lines = detail["lines"].as_array().unwrap();
    let won = |line: &Value, code: &str| {
        let deductions = line["deductions"].as_array().unwrap();
        let line = deductions.iter().find(|d| d["code"] == code).unwrap();
        line["amount_won"].as_i64().unwrap()
    };
    lines
        .iter()
        .map(|line| {
            let employer = &line["employer_contributions"];
            let provisional = !line["provisional_rate_codes"]
                .as_array()
                .unwrap()
                .is_empty();
            assert_eq!(
                employer["employment_stabilization"]["provisional"],
                provisional
            );
            assert_eq!(won(line, "INCOME_TAX"), 74_350);
            (
                won(line, "NATIONAL_PENSION"),
                won(line, "EMPLOYMENT_INSURANCE"),
                provisional,
                employer["assessment_month"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn wages_paid_the_month_after_are_charged_and_counted_in_the_month_worked(pool: PgPool) {
    let shop = shop(pool).await;
    // The tenth of January 2027 is a Sunday, so that group pays on the Friday before.
    for (day, december_paid) in [(10, date!(2027 - 01 - 08)), (11, date!(2027 - 01 - 11))] {
        let site = shop.site().await;
        let group = shop.group(site).await;
        let long_ago = date!(2020 - 01 - 02);
        let stays = shop.person(site, long_ago, None).await;
        let last_day = Some(date!(2026 - 12 - 31));
        let leaver = shop.person(site, long_ago, last_day).await;
        let hired = shop.person(site, DECEMBER, None).await;

        // Both runs open beside each other: December's work paid in January, January's in February.
        let december = shop.run(site, group, JANUARY, LAST_MONTH, day).await;
        let january = shop.run(site, group, FEBRUARY, LAST_MONTH, day).await;
        assert_eq!(december.pay_date, december_paid);
        let on_december = shop.listed(&december).await;
        assert_eq!(
            on_december.len(),
            3,
            "the leaver and the new hire worked in December"
        );
        let on_january = shop.listed(&january).await;
        assert_eq!(on_january.len(), 2);
        assert!(!on_january.contains(&leaver.employee));

        // The month the run is named after is not the month its premiums are for.
        let (status, refused) = shop.pay(&december, &on_december, "2027-01").await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        let (status, detail) = shop.pay(&december, &on_december, "2026-12").await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        let of_december = (142_500, 27_000, false, "2026-12".to_owned());
        assert_eq!(premiums(&detail), vec![of_december; 3]);
        let (status, detail) = shop.pay(&january, &on_january, "2027-01").await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        let of_january = (150_000, 27_000, true, "2027-01".to_owned());
        assert_eq!(premiums(&detail), vec![of_january; 2]);

        shop.issue(&december).await;
        shop.issue(&january).await;
        let once = |month: &str| (3_000_000, vec![month.to_owned()]);
        for person in [&stays, &hired] {
            assert_eq!(shop.year(person, 2026).await, once("2026-12"));
            assert_eq!(shop.year(person, 2027).await, once("2027-01"));
        }
        assert_eq!(shop.year(&leaver, 2026).await, once("2026-12"));
        assert_eq!(shop.year(&leaver, 2027).await, (0, Vec::new()));
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_period_over_new_year_belongs_to_the_month_it_ends_in(pool: PgPool) {
    let shop = shop(pool).await;
    // 16 December to 15 January, named after the month it ends in or the one it starts in.
    for (month, base, day, paid) in [
        (JANUARY, sixteenth(-1), 25, date!(2027 - 01 - 25)),
        (DECEMBER, sixteenth(0), 31, date!(2026 - 12 - 31)),
    ] {
        let site = shop.site().await;
        let group = shop.group(site).await;
        let person = shop.person(site, date!(2020 - 01 - 02), None).await;
        let run = shop.run(site, group, month, base, day).await;
        assert_eq!(run.pay_date, paid);
        let (status, detail) = shop.pay(&run, &[person.employee], "2027-01").await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        let of_january = (150_000, 27_000, true, "2027-01".to_owned());
        assert_eq!(premiums(&detail), [of_january]);
        shop.issue(&run).await;
        assert_eq!(shop.year(&person, 2026).await.0, 0);
        assert_eq!(shop.year(&person, 2027).await.0, 3_000_000);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_month_paid_by_two_groups_is_assessed_once(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let person = shop.person(site, date!(2020 - 01 - 02), None).await;
    let same_month = shop.group(site).await;
    let december = shop.run(site, same_month, DECEMBER, THIS_MONTH, 25).await;
    let (status, detail) = shop.pay(&december, &[person.employee], "2026-12").await;
    assert_eq!(status, StatusCode::OK, "{detail}");

    // The group they move to pays December's work in January, which they have been paid for.
    let month_after = shop.group(site).await;
    let since = date!(2020 - 01 - 02);
    shop.assign(&person, month_after, since, None).await;
    let again = shop.run(site, month_after, JANUARY, LAST_MONTH, 11).await;
    assert!(shop.listed(&again).await.is_empty());
    let (status, refused) = shop.pay(&again, &[person.employee], "2026-12").await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    let january = shop.run(site, month_after, FEBRUARY, LAST_MONTH, 11).await;
    let (status, detail) = shop.pay(&january, &[person.employee], "2027-01").await;
    assert_eq!(status, StatusCode::OK, "{detail}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_move_to_a_group_paying_within_the_month_leaves_no_month_unpaid(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let person = shop.person(site, date!(2020 - 01 - 02), None).await;
    let (month_after, same_month) = (shop.group(site).await, shop.group(site).await);
    let since = date!(2020 - 01 - 02);
    shop.assign(&person, month_after, since, Some(JANUARY))
        .await;
    shop.assign(&person, same_month, JANUARY, None).await;

    // Both runs are named January: one pays December's work, the other January's.
    let december = shop.run(site, month_after, JANUARY, LAST_MONTH, 10).await;
    let january = shop.run(site, same_month, JANUARY, THIS_MONTH, 25).await;
    for (run, month) in [(&december, "2026-12"), (&january, "2027-01")] {
        assert_eq!(shop.listed(run).await, [person.employee], "{month}");
        let (status, detail) = shop.pay(run, &[person.employee], month).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(premiums(&detail)[0].3, month);
        shop.issue(run).await;
    }
    for (year, month) in [(2026, "2026-12"), (2027, "2027-01")] {
        let paid = shop.year(&person, year).await;
        assert_eq!(paid, (3_000_000, vec![month.to_owned()]));
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn retro_pay_joins_a_run_of_the_year_it_was_worked_in(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let group = shop.group(site).await;
    let person = shop.person(site, date!(2020 - 01 - 02), None).await;
    let december = shop.run(site, group, JANUARY, LAST_MONTH, 10).await;
    let mut tx = shop.pool.begin().await.unwrap();
    for (month, refusal) in [
        ("2026-11", None),
        ("2027-01", Some("retro_source_period_other_year")),
    ] {
        let input = json!({"employee_id": person.employee, "source_period": month,
            "source_period_end": month, "reason": "Raise agreed late", "delta_base_won": 100_000});
        let answer = create_retro_adjustment_in_tx(
            &mut tx,
            *shop.org.as_uuid(),
            december.id,
            *shop.actor.as_uuid(),
            serde_json::from_value(input).unwrap(),
        )
        .await;
        let code = answer.err().and_then(|refused| match refused {
            LifecycleError::Refused(refused) => refused.code,
            other => panic!("{other:?}"),
        });
        assert_eq!(code, refusal, "{month}");
    }
}

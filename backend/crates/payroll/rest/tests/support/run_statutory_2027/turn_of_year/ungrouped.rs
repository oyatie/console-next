// SPDX-License-Identifier: LicenseRef-Proprietary
//! Someone the employer employs and no pay group holds: a run asks about their unpaid days however many
//! groups there are, one run alone, and until the days are listed, settled or answered.
use super::moved::{LONG_AGO, days};
use super::shop::{Run, Shop, shop};
use super::*;
use std::slice::from_ref;

/// The same days of someone whom no pay group holds, where the employer has several.
fn of_no_group(from: &str, to: &str) -> Value {
    let mut asked = days(from, to);
    asked["no_pay_group"] = json!(true);
    asked
}

impl Shop {
    async fn asks_again(&self, run: &Run) -> Vec<(Uuid, Value)> {
        self.call("POST", run, "/calculate", None).await;
        self.asked_days(run).await
    }
}

/// Reproduces a question that ended unanswered, with the run ready to approve, once the employer had a second group.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_group_leaves_an_unpaid_month_asked_about(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let group = shop.group(site).await;
    let colleague = shop.person(site, LONG_AGO, None).await;
    let january = shop.run(site, group, JANUARY, THIS_MONTH, 25).await;
    shop.pays(&january, &[colleague.employee], "2027-01").await;
    shop.approved(&january).await;
    let late = shop.person(site, LONG_AGO, None).await;
    let february = shop.run(site, group, FEBRUARY, THIS_MONTH, 25).await;
    let both = [colleague.employee, late.employee];
    shop.pays(&february, &both, "2027-02").await;
    let unpaid = (late.employee, days("2027-01-01", "2027-01-31"));
    assert_eq!(shop.asked_days(&february).await, from_ref(&unpaid));

    let second = shop.group(site).await;
    let of_none = (late.employee, of_no_group("2027-01-01", "2027-01-31"));
    assert_eq!(shop.asks_again(&february).await, [of_none]);
    // The new group pays them from March: the month before it stays with the run that asked.
    let march = date!(2027 - 03 - 01);
    shop.assign(&late, second, march, None).await;
    assert_eq!(shop.asks_again(&february).await, [unpaid]);

    // An answer ends it, and another calculation asks no second time.
    shop.decide(&february, json!({"action": "CONFIRM"})).await;
    shop.call("POST", &february, "/calculate", None).await;
    let answered = (
        json!(late.employee),
        days("2027-01-01", "2027-01-31"),
        json!("CONFIRMED"),
    );
    assert_eq!(shop.asked(&february).await, [answered]);
}

/// Put into the new group from the unpaid month on, they are that group's to pay: its run is waited for, and the
/// question ends when it lists them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_unpaid_month_given_to_a_new_group_waits_for_its_run(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let first = shop.group(site).await;
    let colleague = shop.person(site, LONG_AGO, None).await;
    shop.assign(&colleague, first, LONG_AGO, None).await;
    let people = [colleague.employee];
    let january = shop.run(site, first, JANUARY, THIS_MONTH, 25).await;
    shop.pays(&january, &people, "2027-01").await;
    shop.approved(&january).await;
    let february = shop.run(site, first, FEBRUARY, THIS_MONTH, 25).await;
    let late = shop.person(site, LONG_AGO, None).await;
    shop.pays(&february, &people, "2027-02").await;
    let unpaid = (late.employee, days("2027-01-01", "2027-02-28"));
    assert_eq!(shop.asked_days(&february).await, [unpaid]);

    let second = shop.group(site).await;
    shop.assign(&late, second, JANUARY, None).await;
    let asked = shop.asks_again(&february).await;
    assert_eq!(asked.len(), 1, "{asked:?}");
    let awaited = &asked[0].1["awaited_days"][0];
    let span = (&awaited["from"], &awaited["to"]);
    assert_eq!(span, (&json!("2027-01-01"), &json!("2027-01-31")));
    assert_eq!(asked[0].1["unlisted_days"], Value::Null);

    shop.run(site, second, JANUARY, THIS_MONTH, 25).await;
    assert_eq!(shop.asks_again(&february).await, []);
}

/// Two groups from the start and both months closed before anybody entered the person.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn someone_in_neither_of_two_groups_is_asked_about_once(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let (groups, colleagues) = shop.groups(site).await;
    let runs = [
        shop.run(site, groups[0], JANUARY, THIS_MONTH, 25).await,
        shop.run(site, groups[1], JANUARY, THIS_MONTH, 25).await,
    ];
    let nobodys = shop.person(site, LONG_AGO, None).await;
    // Whoever left before the month is no question, nor is another employer's person or somebody a group holds.
    shop.person(site, LONG_AGO, JANUARY.previous_day()).await;
    shop.person(shop.site().await, LONG_AGO, None).await;
    let grouped = shop.person(site, LONG_AGO, None).await;
    shop.assign(&grouped, groups[1], LONG_AGO, None).await;

    for (run, colleague) in runs.iter().zip(colleagues) {
        shop.pays(run, &[colleague], "2027-01").await;
    }
    let of_none = (nobodys.employee, of_no_group("2027-01-01", "2027-01-31"));
    let of_group = (grouped.employee, days("2027-01-01", "2027-01-31"));
    assert_eq!(shop.asked_days(&runs[0]).await, from_ref(&of_none));
    assert_eq!(shop.asked_days(&runs[1]).await, from_ref(&of_group));
    assert_eq!(shop.asks_again(&runs[0]).await, [of_none]);
    assert_eq!(shop.asks_again(&runs[1]).await, from_ref(&of_group));

    // Put into the second group from its next month on, they are asked about where they were.
    shop.assign(&nobodys, groups[1], FEBRUARY, None).await;
    let january = (nobodys.employee, days("2027-01-01", "2027-01-31"));
    assert_eq!(shop.asks_again(&runs[1]).await, [of_group]);
    assert_eq!(shop.asks_again(&runs[0]).await, [january]);
}

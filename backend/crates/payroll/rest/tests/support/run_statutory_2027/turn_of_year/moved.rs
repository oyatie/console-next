// SPDX-License-Identifier: LicenseRef-Proprietary
//! Someone who moves between pay groups whose months end on different days: the run that leaves
//! them out asks about the days that no run lists, so that nobody goes unpaid unseen.
use super::shop::{Run, Shop, Site, shop};
use super::*;

pub(super) const LONG_AGO: Date = date!(2020 - 01 - 02);

impl Shop {
    /// The days the run asks about, by person, with the state of each question.
    pub(super) async fn asked(&self, run: &Run) -> Vec<(Value, Value, Value)> {
        let read = self.call("GET", run, "/exceptions", None).await;
        assert_eq!(read["total"], read["items"].as_array().unwrap().len());
        let items = read["items"].as_array().unwrap().iter();
        items
            .map(|item| {
                assert_eq!(
                    (&item["kind"], &item["severity"]),
                    (&json!("PRORATION"), &json!("warn"))
                );
                let mut days = item["detail"].clone();
                let of_run = days.as_object_mut().unwrap();
                of_run.remove("carried_from_exception_id");
                (item["employee_id"].clone(), days, item["status"].clone())
            })
            .collect()
    }

    pub(super) async fn call(
        &self,
        method: &str,
        run: &Run,
        what: &str,
        body: Option<Value>,
    ) -> Value {
        let path = format!("/api/v1/payroll/runs/{}{what}", run.id);
        let (status, read) = send(&self.rt, &self.keys, method, &path, &self.token, body).await;
        assert_eq!(status, StatusCode::OK, "{read}");
        read
    }

    /// Decides on the only question of the run.
    pub(super) async fn decide(&self, run: &Run, mut decision: Value) {
        let read = self.call("GET", run, "/exceptions", None).await;
        decision["expected_version"] = read["decision_version"].clone();
        let id = read["items"][0]["id"].as_str().unwrap();
        let resolve = format!("/exceptions/{id}/resolve");
        self.call("POST", run, &resolve, Some(decision)).await;
    }

    /// Two groups of an employer, each with a colleague who stays in it, and what they are called.
    pub(super) async fn groups(&self, site: Site) -> ([Uuid; 2], [Uuid; 2]) {
        let groups = [self.group(site).await, self.group(site).await];
        let mut colleagues = Vec::new();
        for group in groups {
            let colleague = self.person(site, LONG_AGO, None).await;
            self.assign(&colleague, group, LONG_AGO, None).await;
            colleagues.push(colleague.employee);
        }
        (groups, colleagues.try_into().unwrap())
    }
}

pub(super) fn days(from: &str, to: &str) -> Value {
    json!({"unlisted_days": [{"from": from, "to": to}]})
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_between_two_calendars_that_no_run_lists_are_asked_about(pool: PgPool) {
    let shop = shop(pool).await;
    let calendar = |month| (month, THIS_MONTH);
    let mid_month = (JANUARY, sixteenth(-1));
    let first_half = Some(days("2027-01-01", "2027-01-15"));
    let (mut wanted, mut found) = (Vec::new(), Vec::new());
    for (case, before, after, moved, left, asked) in [
        // To 16 December - 15 January, after December was paid as a month.
        (
            "1 Jan",
            calendar(DECEMBER),
            mid_month,
            JANUARY,
            None,
            first_half.clone(),
        ),
        (
            "16 Dec",
            calendar(DECEMBER),
            mid_month,
            date!(2026 - 12 - 16),
            None,
            first_half,
        ),
        (
            "1 Jan, left on the 10th",
            calendar(DECEMBER),
            mid_month,
            JANUARY,
            Some(date!(2027 - 01 - 10)),
            Some(days("2027-01-01", "2027-01-10")),
        ),
        // Back to the month, after 16 December - 15 January was paid.
        (
            "back",
            mid_month,
            calendar(JANUARY),
            JANUARY,
            None,
            Some(days("2027-01-16", "2027-01-31")),
        ),
        // The first group pays the whole month.
        (
            "same",
            calendar(JANUARY),
            calendar(JANUARY),
            date!(2027 - 01 - 10),
            None,
            None,
        ),
    ] {
        let site = shop.site().await;
        let (groups, colleagues) = shop.groups(site).await;
        let person = shop.person(site, LONG_AGO, left).await;
        shop.assign(&person, groups[0], LONG_AGO, Some(moved)).await;
        shop.assign(&person, groups[1], moved, None).await;
        let first = shop.run(site, groups[0], before.0, before.1, 25).await;
        assert!(
            shop.listed(&first).await.contains(&person.employee),
            "{case}"
        );
        let next = shop.run(site, groups[1], after.0, after.1, 25).await;
        assert_eq!(shop.listed(&next).await, [colleagues[1]], "{case}");

        let (status, detail) = shop.pay(&next, &[colleagues[1]], "2027-01").await;
        assert_eq!(status, StatusCode::OK, "{case}: {detail}");
        let asks = usize::from(asked.is_some());
        let asked = asked.map(|days| (json!(person.employee), days, json!("OPEN")));
        wanted.push((case, asks, Vec::from_iter(asked)));
        // Another calculation asks no second time.
        shop.call("POST", &next, "/calculate", None).await;
        let run = shop.call("GET", &next, "", None).await;
        let open = run["exceptions_open"].as_u64().unwrap() as usize;
        found.push((case, open, shop.asked(&next).await));
    }
    assert_eq!(found, wanted);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn someone_registered_after_the_only_group_closed_is_asked_about_and_carried(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let group = shop.group(site).await;
    let colleague = shop.person(site, LONG_AGO, None).await.employee;
    let december = shop.run(site, group, DECEMBER, THIS_MONTH, 25).await;
    let late = shop.person(site, date!(2026 - 12 - 11), None).await;
    // Another employer's person is none of this run's business.
    let elsewhere = shop.site().await;
    shop.person(elsewhere, LONG_AGO, None).await;
    let (status, detail) = shop.pay(&december, &[colleague], "2026-12").await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let missed = days("2026-12-11", "2026-12-31");
    let asked = [(json!(late.employee), missed, json!("OPEN"))];
    assert_eq!(shop.asked(&december).await, asked);
    let submit = format!("/api/v1/payroll/runs/{}/submit", december.id);
    let sent = send(&shop.rt, &shop.keys, "POST", &submit, &shop.token, None).await;
    assert_eq!(sent.0, StatusCode::CONFLICT, "{}", sent.1);
    assert_eq!(sent.1["error"]["code"], "exceptions_open");

    // Held, the days are asked about on the next run, which lists the person.
    let hold = json!({"action": "HOLD", "reason": "Pay in January"});
    shop.decide(&december, hold).await;
    let january = shop.run(site, group, JANUARY, THIS_MONTH, 25).await;
    let both = [colleague, late.employee];
    let (status, detail) = shop.pay(&january, &both, "2027-01").await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(shop.asked(&january).await, asked);
    shop.call("POST", &december, "/calculate", None).await;
    assert_eq!(shop.asked(&december).await[0].2, "HELD");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn days_another_group_has_yet_to_pay_name_it_until_its_run_closes(pool: PgPool) {
    let shop = shop(pool).await;
    let site = shop.site().await;
    let (groups, colleagues) = shop.groups(site).await;
    let person = shop.person(site, LONG_AGO, None).await;
    shop.assign(&person, groups[0], LONG_AGO, Some(JANUARY))
        .await;
    shop.assign(&person, groups[1], JANUARY, None).await;
    let january = shop.run(site, groups[1], JANUARY, sixteenth(-1), 25).await;
    let (status, detail) = shop.pay(&january, &[colleagues[1]], "2027-01").await;
    assert_eq!(status, StatusCode::OK, "{detail}");

    // rls-arming: ok owner reads the name the answer gives, and hides it below.
    let name: String = sqlx::query_scalar("SELECT name FROM pay_groups WHERE id=$1")
        .bind(groups[0])
        .fetch_one(&shop.pool)
        .await
        .unwrap();
    // The first group pays December. Its next month begins after they left it.
    let mut whole = days("2027-01-01", "2027-01-15");
    whole["awaited_days"] = json!([{"from": "2026-12-16", "to": "2026-12-31"}]);
    let mut named = whole.clone();
    named["awaited_days"][0]["pay_group"] = json!(name);
    let of_person = |days: Value, status: &str| [(json!(person.employee), days, json!(status))];
    let asked = shop.asked(&january).await;
    assert_eq!(asked, of_person(named.clone(), "OPEN"));

    // Whoever reads this run may not know that a restricted group exists.
    let restrict = "UPDATE pay_groups SET sensitive=$2 WHERE id=$1";
    for (sensitive, shown) in [(true, &whole), (false, &named)] {
        sqlx::query(restrict)
            .bind(groups[0])
            .bind(sensitive)
            .execute(&shop.pool)
            .await
            .unwrap();
        shop.call("POST", &january, "/calculate", None).await;
        assert_eq!(shop.asked(&january).await, of_person(shown.clone(), "OPEN"));
    }

    // What was confirmed stays confirmed, until the days it was confirmed for change.
    shop.decide(&january, json!({"action": "CONFIRM"})).await;
    shop.call("POST", &january, "/calculate", None).await;
    let asked = shop.asked(&january).await;
    assert_eq!(asked, of_person(named, "CONFIRMED"));

    // December's run lists them for December: nobody pays the first half of January.
    let december = shop.run(site, groups[0], DECEMBER, THIS_MONTH, 25).await;
    assert!(shop.listed(&december).await.contains(&person.employee));
    shop.call("POST", &january, "/calculate", None).await;
    let unpaid = of_person(days("2027-01-01", "2027-01-15"), "OPEN");
    assert_eq!(shop.asked(&january).await, unpaid);

    // They move on 1 February instead: January is the first group's to pay.
    let since = date!(2027 - 02 - 01);
    // rls-arming: ok owner stands in for the corrected membership.
    sqlx::query(
        "UPDATE employee_pay_group_assignments SET superseded_at=now() WHERE employee_id=$1",
    )
    .bind(person.employee)
    .execute(&shop.pool)
    .await
    .unwrap();
    shop.assign(&person, groups[0], LONG_AGO, Some(since)).await;
    shop.assign(&person, groups[1], since, None).await;
    shop.call("POST", &january, "/calculate", None).await;
    assert_eq!(shop.asked(&january).await, []);
    let run = shop.call("GET", &january, "", None).await;
    assert_eq!(
        (&run["exceptions_open"], &run["exceptions_total"]),
        (&json!(0), &json!(0))
    );
}

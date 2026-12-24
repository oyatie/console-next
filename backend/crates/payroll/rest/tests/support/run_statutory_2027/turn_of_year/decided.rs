// SPDX-License-Identifier: LicenseRef-Proprietary
//! What stops the approval of a submitted run, and what leaves an answered question answered.
use super::moved::LONG_AGO;
use super::shop::{Shop, shop};
use super::*;

impl Shop {
    /// Makes `day` the day the rosters and the questions are read on.
    async fn stand_on(&self, day: Date) {
        // rls-arming: ok owner stands in for the passing of time.
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE OR REPLACE FUNCTION entity_today() RETURNS DATE LANGUAGE sql STABLE PARALLEL SAFE \
             AS $$ SELECT DATE '{day}' $$"
        )))
        .execute(&self.pool)
        .await
        .unwrap();
    }
}

/// No roster lists anyone before the day they are hired, so nobody hired on a day to come stops
/// an approval. Once that day is there they do, or the next run asks about them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_hire_still_to_come_does_not_stop_the_approval(pool: PgPool) {
    let shop = shop(pool).await;
    let decider = shop.decider().await;
    let hired = date!(2027 - 01 - 13);
    for (today, stops) in [
        (date!(2026 - 12 - 24), false),
        (hired.previous_day().unwrap(), false),
        (hired, true),
    ] {
        shop.stand_on(date!(2026 - 12 - 24)).await;
        let site = shop.site().await;
        let group = shop.group(site).await;
        let colleague = shop.person(site, LONG_AGO, None).await;
        let january = shop.run(site, group, JANUARY, sixteenth(-1), 25).await;
        shop.pays(&january, &[colleague.employee], "2027-01").await;
        shop.call("POST", &january, "/submit", None).await;
        let late = shop.person(site, hired, None).await;
        let after = shop.person(site, date!(2027 - 01 - 20), None).await;

        shop.stand_on(today).await;
        let read = shop.call("GET", &january, "", None).await;
        assert_eq!(read["can_withdraw"], stops, "{today}");
        let approve = json!({"decision": "APPROVE"});
        let (status, read) = shop.post(&decider, &january, "decision", approve).await;
        if stops {
            assert_eq!(status, StatusCode::CONFLICT, "{today}: {read}");
            assert_eq!(read["error"]["code"], "days_not_listed");
            continue;
        }
        assert_eq!(status, StatusCode::OK, "{today}: {read}");
        assert_eq!(shop.asked_days(&january).await, []);

        shop.stand_on(date!(2027 - 02 - 16)).await;
        let february = shop.run(site, group, FEBRUARY, sixteenth(-1), 25).await;
        let everyone = [colleague.employee, late.employee, after.employee];
        shop.pays(&february, &everyone, "2027-02").await;
        let missed = moved::days("2027-01-13", "2027-01-15");
        assert_eq!(shop.asked_days(&february).await, [(late.employee, missed)]);
    }
}

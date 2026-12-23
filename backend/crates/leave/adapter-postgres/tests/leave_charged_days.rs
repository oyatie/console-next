// SPDX-License-Identifier: LicenseRef-Proprietary
//! The charged days of a leave, in the form they are sent and stored in.
#![allow(clippy::unwrap_used)]

use console_kernel_core::Date;
use console_leave_domain::{LeaveDateCharge, LeaveUnits, WorkObligation};
use sqlx::PgPool;
use time::macros::date;

/// The units charged for leave from `from` to `to`, where `days` are the days named.
async fn charge(pool: &PgPool, from: Date, to: Date, days: &[Date]) -> Result<String, sqlx::Error> {
    let charges: Vec<_> = days
        .iter()
        .map(|day| LeaveDateCharge {
            date: *day,
            obligation: WorkObligation::Scheduled { minutes: 480 },
            units: LeaveUnits::ONE_DAY,
        })
        .collect();
    let source = serde_json::json!({"kind": "test", "reference": "calendar", "revision": "1"});
    sqlx::query_scalar(
        "SELECT charge_units::text FROM leave_api.canonical_charge_snapshot( \
           gen_random_uuid(),'annual',NULL,$1,$2,$3,$4,$4,'[]')",
    )
    .bind(from)
    .bind(to)
    .bind(serde_json::to_value(charges).unwrap())
    .bind(source)
    .fetch_one(pool)
    .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn leave_is_charged_on_every_day_of_the_year(pool: PgPool) {
    let mut day = date!(2027 - 12 - 31);
    while day <= date!(2029 - 01 - 01) {
        assert_eq!(
            charge(&pool, day, day, &[day]).await.unwrap(),
            "1.000000",
            "{day}"
        );
        day = day.next_day().unwrap();
    }
    let new_year = [
        date!(2027 - 01 - 01),
        date!(2026 - 12 - 31),
        date!(2027 - 01 - 02),
    ];
    let units = charge(&pool, new_year[1], new_year[2], &new_year).await;
    assert_eq!(units.unwrap(), "3.000000");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_charge_names_each_day_of_the_leave_once(pool: PgPool) {
    let (first, second, third) = (
        date!(2027 - 01 - 04),
        date!(2027 - 01 - 05),
        date!(2027 - 01 - 06),
    );
    for days in [
        vec![first, third],
        vec![first, second, second],
        vec![first, second, date!(2027 - 01 - 07)],
        vec![date!(2027 - 01 - 03), second, third],
    ] {
        let refused = charge(&pool, first, third, &days).await.unwrap_err();
        assert!(
            refused
                .to_string()
                .contains("leave_charge.incomplete_date_evidence"),
            "{refused}"
        );
    }
}

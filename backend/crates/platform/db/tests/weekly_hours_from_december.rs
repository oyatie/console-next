// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
//! The weekly 40-hour rule starts in December 2026 on a database upgraded later, and stays where it is on one
//! upgraded before.
use sqlx::PgPool;
use time::{Date, macros::date};

const STEP: &str = include_str!("../migrations/20261225150110000_weekly_hours_from_december.sql");

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_later_first_month_becomes_december_and_an_earlier_one_stays(pool: PgPool) {
    const DECEMBER: Date = date!(2026 - 12 - 01);
    const NOVEMBER: Date = date!(2026 - 11 - 01);
    let first_month = async || -> Vec<(String, Date)> {
        sqlx::query_as("SELECT rule_version, effective_month FROM attendance_recognition_rules")
            .fetch_all(&pool)
            .await
            .unwrap()
    };
    // Every step has run: whenever that was, the rule holds in December.
    assert!(first_month().await[0].1 <= DECEMBER);
    for (ran_in, starts) in [
        (date!(2027 - 01 - 01), DECEMBER),
        (date!(2027 - 02 - 01), DECEMBER),
        (DECEMBER, DECEMBER),
        (NOVEMBER, NOVEMBER),
    ] {
        sqlx::query("UPDATE attendance_recognition_rules SET effective_month = $1")
            .bind(ran_in)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::raw_sql(STEP).execute(&pool).await.unwrap();
        let expected = ("ATTENDANCE_RECOGNITION_V2".to_owned(), starts);
        assert_eq!(first_month().await, [expected], "upgraded in {ran_in}");
    }
}

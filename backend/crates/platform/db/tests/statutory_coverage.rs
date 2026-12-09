// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, OffsetDateTime, macros::date};

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
// REFDATA-2027 S1/S2: see the next statutory/calendar cliff 90 days ahead.
const COVERAGE_HORIZON_DAYS: i64 = 90;

#[derive(Clone, Copy)]
struct Obligation {
    code: &'static str,
    from: Date,
    reason: &'static str,
    watch_url: &'static str,
    expires_on: Date,
}
// All 2027 statutory rates, bands, and withholding tables are populated through
// 2027-12-31 (using provisional carry-forward where 2027 notices are pending,
// pay on time and settle later). Keep empty active waiver/watch lists so any
// regression in 2027 coverage fails immediately.
const WAIVERS: &[Obligation] = &[];
const WATCHES: &[Obligation] = &[];

type Gap = (String, Date, String);
async fn coverage_gaps(
    conn: &mut PgConnection,
    today: Date,
    horizon: i64,
    waivers: &[Obligation],
    watches: &[Obligation],
) -> Vec<Gap> {
    // S1's provisional EI row is not the promulgated 2027 change promised by MOEL 19866.
    let settled: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM payroll_statutory_rates \
         WHERE code = 'EMPLOYMENT_INSURANCE_EMPLOYEE' AND effective_from <= '2027-01-01' \
         AND effective_to_exclusive > '2027-01-01' AND provenance_ko NOT LIKE '%미공포%')",
    )
    .fetch_one(&mut *conn)
    .await
    .unwrap();
    if !settled {
        assert!(
            watches
                .iter()
                .any(|w| w.code == "EMPLOYMENT_INSURANCE_EMPLOYEE"
                    && w.from == date!(2027 - 01 - 01)),
            "WATCH_REQUIRED: EMPLOYMENT_INSURANCE_EMPLOYEE 2027-01-01"
        );
    }
    let codes: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT (regexp_matches(pg_get_constraintdef(c.oid), $re$'([^']+)'$re$, 'g'))[1] \
         FROM pg_constraint c WHERE c.conrelid = 'payroll_statutory_rates'::regclass AND c.contype = 'c' \
         AND c.conkey = ARRAY[(SELECT attnum FROM pg_attribute WHERE attrelid = c.conrelid AND attname = 'code')]::smallint[]"
    ).fetch_all(&mut *conn).await.unwrap();
    assert!(
        !codes.is_empty(),
        "coverage cannot silently skip the code CHECK"
    );
    let counts: Vec<(String, Date, i64)> = sqlx::query_as(
        "SELECT code, day::date, (SELECT count(*) FROM payroll_statutory_rates r \
         WHERE r.code = codes.code AND r.effective_from <= day::date AND r.effective_to_exclusive > day::date) \
         FROM unnest($1::text[]) AS codes(code) CROSS JOIN generate_series($2::date::timestamp, $3::date::timestamp, interval '1 day') AS days(day)"
    ).bind(&codes).bind(today).bind(today + Duration::days(horizon)).fetch_all(&mut *conn).await.unwrap();
    let missing_years: Vec<i32> = sqlx::query_scalar(
        "SELECT year FROM generate_series($1::integer, $2::integer) AS years(year) \
         WHERE NOT EXISTS (SELECT 1 FROM attendance_public_holidays \
         WHERE holiday_date >= make_date(year, 1, 1) AND holiday_date < make_date(year + 1, 1, 1))",
    )
    .bind(today.year())
    .bind((today + Duration::days(horizon)).year())
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    let mut gaps: Vec<Gap> = missing_years
        .into_iter()
        .map(|year| {
            (
                "ATTENDANCE_PUBLIC_HOLIDAYS".into(),
                Date::from_ordinal_date(year, 1).unwrap(),
                "YEAR_NOT_LOADED".into(),
            )
        })
        .collect();
    for obligation in waivers.iter().chain(watches) {
        assert!(codes.iter().any(|code| code == obligation.code));
        assert!(obligation.expires_on <= obligation.from && !obligation.reason.trim().is_empty());
        assert!(obligation.watch_url.starts_with("https://"));
        if today >= obligation.expires_on {
            gaps.push((
                obligation.code.into(),
                obligation.expires_on,
                format!("EXPIRED: {} {}", obligation.reason, obligation.watch_url),
            ));
        }
    }
    for (code, day, count) in counts {
        let waived = count == 0
            && waivers
                .iter()
                .any(|w| w.code == code && day >= w.from && today < w.expires_on);
        if count != 1 && !waived {
            gaps.push((code, day, format!("COVERAGE_COUNT={count}")));
        }
    }
    gaps
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn payroll_rates_cover_fixed_and_live_90_day_horizons(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    for today in [
        date!(2026 - 11 - 01),
        OffsetDateTime::now_utc().date(),
        date!(2026 - 12 - 25),
    ] {
        let gaps = coverage_gaps(&mut conn, today, COVERAGE_HORIZON_DAYS, WAIVERS, WATCHES).await;
        assert!(gaps.is_empty(), "{today}: {gaps:#?}");
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn holiday_editions_cover_every_year_touched_by_the_horizon(pool: PgPool) {
    let today = date!(2026 - 11 - 01);
    let mut tx = pool.begin().await.unwrap();
    let gaps = coverage_gaps(&mut tx, today, COVERAGE_HORIZON_DAYS, WAIVERS, WATCHES).await;
    assert!(gaps.is_empty(), "{gaps:#?}");
    for year in [2026, 2027] {
        sqlx::query("DELETE FROM attendance_public_holidays WHERE edition = $1")
            .bind(year.to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let gaps = coverage_gaps(&mut tx, today, COVERAGE_HORIZON_DAYS, WAIVERS, WATCHES).await;
        assert!(
            gaps.iter().any(|g| g.0 == "ATTENDANCE_PUBLIC_HOLIDAYS"
                && g.1.year() == year
                && g.2 == "YEAR_NOT_LOADED"),
            "{gaps:#?}"
        );
    }
    // The final horizon day is inclusive: crossing into 2027 must check that edition.
    let before = coverage_gaps(&mut tx, date!(2026 - 10 - 03), 89, WAIVERS, WATCHES).await;
    assert!(
        !before
            .iter()
            .any(|g| g.0 == "ATTENDANCE_PUBLIC_HOLIDAYS" && g.1.year() == 2027)
    );
    let at = coverage_gaps(
        &mut tx,
        date!(2026 - 10 - 03),
        COVERAGE_HORIZON_DAYS,
        WAIVERS,
        WATCHES,
    )
    .await;
    assert!(
        at.iter()
            .any(|g| g.0 == "ATTENDANCE_PUBLIC_HOLIDAYS" && g.1 == date!(2027 - 01 - 01))
    );
}

#[sqlx::test(migrator = "MIGRATOR")]
#[should_panic(expected = "WATCH_REQUIRED: EMPLOYMENT_INSURANCE_EMPLOYEE 2027-01-01")]
async fn an_empty_watch_list_cannot_hide_an_unpromulgated_rate(pool: PgPool) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query(
        "UPDATE payroll_statutory_rates SET provenance_ko = '미공포' \
         WHERE code = 'EMPLOYMENT_INSURANCE_EMPLOYEE' AND effective_from = '2027-01-01'",
    )
    .execute(&mut *tx)
    .await
    .unwrap();
    coverage_gaps(
        &mut tx,
        date!(2026 - 11 - 01),
        COVERAGE_HORIZON_DAYS,
        WAIVERS,
        &[],
    )
    .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
#[should_panic(expected = "WATCH_REQUIRED: EMPLOYMENT_INSURANCE_EMPLOYEE 2027-01-01")]
async fn an_empty_watch_list_cannot_hide_a_missing_watched_row(pool: PgPool) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM payroll_statutory_rates WHERE code = 'EMPLOYMENT_INSURANCE_EMPLOYEE' AND effective_from = '2027-01-01'")
        .execute(&mut *tx).await.unwrap();
    coverage_gaps(
        &mut tx,
        date!(2026 - 11 - 01),
        COVERAGE_HORIZON_DAYS,
        WAIVERS,
        &[],
    )
    .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn deleting_each_covered_row_names_its_code_and_first_missing_day(pool: PgPool) {
    let rows: Vec<(String, Date)> = sqlx::query_as("SELECT code, effective_from FROM payroll_statutory_rates WHERE effective_from <= '2027-01-30' AND effective_to_exclusive > '2026-11-01'").fetch_all(&pool).await.unwrap();
    assert!(
        rows.iter()
            .any(|(code, from)| code == "NATIONAL_PENSION_EMPLOYEE"
                && *from == date!(2027 - 01 - 01))
    );
    let deletion_watches = [Obligation {
        code: "EMPLOYMENT_INSURANCE_EMPLOYEE",
        from: date!(2027 - 01 - 01),
        reason: "Synthetic watch to let row-deletion check verify gap reporting on 2027 EI row",
        watch_url: "https://www.law.go.kr/",
        expires_on: date!(2027 - 01 - 01),
    }];
    for (code, from) in rows {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("DELETE FROM payroll_statutory_rates WHERE code = $1 AND effective_from = $2")
            .bind(&code)
            .bind(from)
            .execute(&mut *tx)
            .await
            .unwrap();
        let gaps = coverage_gaps(
            &mut tx,
            date!(2026 - 11 - 01),
            COVERAGE_HORIZON_DAYS,
            WAIVERS,
            &deletion_watches,
        )
        .await;
        let day = from.max(date!(2026 - 11 - 01));
        assert!(
            gaps.iter().any(|g| g.0 == code && g.1 == day),
            "{code} {day}: {gaps:#?}"
        );
        tx.rollback().await.unwrap();
    }
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn zero_row_codes_overlaps_expired_waivers_and_watches_are_red(pool: PgPool) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM payroll_statutory_rates WHERE code = 'MINIMUM_WAGE'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let gaps = coverage_gaps(
        &mut tx,
        date!(2026 - 11 - 01),
        COVERAGE_HORIZON_DAYS,
        WAIVERS,
        WATCHES,
    )
    .await;
    assert_eq!(gaps.iter().filter(|g| g.0 == "MINIMUM_WAGE").count(), 91);
    tx.rollback().await.unwrap();
    let mut conn = pool.acquire().await.unwrap();
    let synthetic_waivers = [Obligation {
        code: "LONG_TERM_CARE_TOTAL",
        from: date!(2027 - 01 - 01),
        reason: "Synthetic expired waiver check",
        watch_url: "https://www.law.go.kr/",
        expires_on: date!(2026 - 12 - 24),
    }];
    for obligation in synthetic_waivers.iter() {
        let gaps = coverage_gaps(
            &mut conn,
            obligation.expires_on,
            COVERAGE_HORIZON_DAYS,
            &synthetic_waivers,
            WATCHES,
        )
        .await;
        assert!(gaps.iter().any(|g| g.0 == obligation.code
            && g.1 == obligation.expires_on
            && g.2.starts_with("EXPIRED:")));
    }
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("UPDATE payroll_statutory_rates SET effective_to_exclusive = '2026-12-01' WHERE code = 'LONG_TERM_CARE_TOTAL' AND effective_from = '2026-01-01'").execute(&mut *tx).await.unwrap();
    let gaps = coverage_gaps(
        &mut tx,
        date!(2026 - 11 - 01),
        COVERAGE_HORIZON_DAYS,
        WAIVERS,
        WATCHES,
    )
    .await;
    assert!(gaps.iter().any(|g| g.0 == "LONG_TERM_CARE_TOTAL"
        && g.1 == date!(2026 - 11 - 01)
        && g.2 == "COVERAGE_COUNT=2"));
}

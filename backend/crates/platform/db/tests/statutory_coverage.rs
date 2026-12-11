// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use sqlx::{PgConnection, PgPool};
use time::{Date, Duration, OffsetDateTime, macros::date};

#[path = "statutory_coverage/obligations.rs"]
mod obligations;

static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("./migrations");
// REFDATA-2027 S1/S2: see the next statutory/calendar cliff 90 days ahead.
const COVERAGE_HORIZON_DAYS: i64 = 90;

// A watch keeps a provisional row green for at most four weeks after it takes
// effect. By then a provenance revision must settle the row; a promulgated value
// that differs from the carried-forward one needs value columns the revision
// table does not have yet.
const MAX_WATCH_DAYS_AFTER_FROM: i64 = 28;

#[derive(Clone, Copy)]
struct Obligation {
    code: &'static str,
    from: Date,
    reason: &'static str,
    watch_url: &'static str,
    expires_on: Date,
}
// A waiver excuses a missing row; it must expire before the row would apply.
const WAIVERS: &[Obligation] = &[];
// A watch names a provisional row: present, used, and labelled provisional on payslips.
const WATCHES: &[Obligation] = &[
    Obligation {
        code: "EMPLOYMENT_INSURANCE_EMPLOYEE",
        from: date!(2027 - 01 - 01),
        reason: "실업급여 보험료율 2.0% 인상 시행령 미공포 — 현행 9/1000 잠정 적용",
        watch_url: "https://www.law.go.kr/LSW/lsHstListR.do?lsId=009842",
        expires_on: date!(2027 - 01 - 29),
    },
    Obligation {
        code: "HEALTH_PREMIUM_BAND",
        from: date!(2027 - 01 - 01),
        reason: "2027년 월별 건강보험료액 상·하한 고시 미발령 — 제2025-222호 잠정 적용",
        watch_url: "https://www.law.go.kr/LSW/admRulInfoR.do?admRulSeq=2100000270472",
        expires_on: date!(2027 - 01 - 29),
    },
    Obligation {
        code: "LONG_TERM_CARE_TOTAL",
        from: date!(2027 - 01 - 01),
        reason: "2027년 장기요양보험료율 0.9994% 의결, 시행령 미개정 — 현행 1314/10000 잠정 적용",
        watch_url: "https://www.law.go.kr/LSW/lsHstListR.do?lsId=010526",
        expires_on: date!(2027 - 01 - 29),
    },
];

type Gap = (String, Date, String);
async fn coverage_gaps(
    conn: &mut PgConnection,
    today: Date,
    horizon: i64,
    waivers: &[Obligation],
    watches: &[Obligation],
) -> Vec<Gap> {
    // The latest insert-only revision states a row's provisional status.
    let provisional: Vec<(String, Date, Option<Date>)> = sqlx::query_as(
        "SELECT r.code, r.effective_from, r.effective_to_exclusive FROM payroll_statutory_rates r \
         LEFT JOIN LATERAL (SELECT provisional_override FROM payroll_statutory_rate_provenance p \
             WHERE p.country_code = COALESCE(r.country_code, 'KR') AND p.code = r.code \
               AND p.effective_from = r.effective_from ORDER BY p.revision DESC LIMIT 1) p ON TRUE \
         WHERE COALESCE(p.provisional_override, r.provisional) ORDER BY r.code, r.effective_from",
    )
    .fetch_all(&mut *conn)
    .await
    .unwrap();
    let last_day = today + Duration::days(horizon);
    for (code, from, to) in &provisional {
        if *from <= last_day && to.is_none_or(|to| to > today) {
            assert!(
                watches.iter().any(|w| w.code == code && w.from == *from),
                "WATCH_REQUIRED: {code} {from}"
            );
        }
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
    for waiver in waivers {
        assert!(
            waiver.expires_on <= waiver.from,
            "WAIVER_AFTER_FROM: {} {}",
            waiver.code,
            waiver.from
        );
    }
    for watch in watches {
        assert!(
            watch.expires_on <= watch.from + Duration::days(MAX_WATCH_DAYS_AFTER_FROM),
            "WATCH_TOO_LONG: {} {}",
            watch.code,
            watch.from
        );
        if !provisional
            .iter()
            .any(|(code, from, _)| code == watch.code && *from == watch.from)
        {
            gaps.push((
                watch.code.into(),
                watch.from,
                "WATCH_NOT_PROVISIONAL".into(),
            ));
        }
    }
    for obligation in waivers.iter().chain(watches) {
        assert!(codes.iter().any(|code| code == obligation.code));
        assert!(!obligation.reason.trim().is_empty());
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
        date!(2026 - 12 - 24),
        date!(2027 - 01 - 02),
        OffsetDateTime::now_utc().date(),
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
async fn deleting_each_covered_row_names_its_code_and_first_missing_day(pool: PgPool) {
    let rows: Vec<(String, Date)> = sqlx::query_as("SELECT code, effective_from FROM payroll_statutory_rates WHERE effective_from <= '2027-01-30' AND effective_to_exclusive > '2026-11-01'").fetch_all(&pool).await.unwrap();
    assert!(
        rows.iter()
            .any(|(code, from)| code == "NATIONAL_PENSION_EMPLOYEE"
                && *from == date!(2027 - 01 - 01))
    );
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
            WATCHES,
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
async fn runtime_role_reads_but_never_writes_the_rate_register(pool: PgPool) {
    const TABLES: [&str; 2] = [
        "payroll_statutory_rates",
        "payroll_statutory_rate_provenance",
    ];
    // A superuser creates the test database, so the owner's default privileges never grant
    // the runtime role DML here. Grant it as they do in production, then replay the
    // migration's own privilege statements: only they can take the DML away.
    sqlx::query(
        "GRANT SELECT, INSERT, UPDATE, DELETE \
         ON payroll_statutory_rates, payroll_statutory_rate_provenance TO console_rt",
    )
    .execute(&pool)
    .await
    .unwrap();
    let migration =
        include_str!("../migrations/20261208000000000_payroll_statutory_2027_provisional.sql");
    for statement in migration.lines().filter(|line| {
        (line.starts_with("REVOKE ") || line.starts_with("GRANT "))
            && TABLES.iter().any(|t| line.contains(&format!(" {t} ")))
    }) {
        sqlx::query(statement).execute(&pool).await.unwrap();
    }
    for table in TABLES {
        for (privilege, expected) in [
            ("SELECT", true),
            ("INSERT", false),
            ("UPDATE", false),
            ("DELETE", false),
            ("TRUNCATE", false),
        ] {
            let granted: bool =
                sqlx::query_scalar("SELECT has_table_privilege('console_rt', $1, $2)")
                    .bind(table)
                    .bind(privilege)
                    .fetch_one(&pool)
                    .await
                    .unwrap();
            assert_eq!(granted, expected, "console_rt {privilege} on {table}");
        }
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! Waivers and watches: dated, bounded, and red once they lapse. A provisional row
//! needs a watch, and its latest insert-only revision decides whether it is provisional.
use super::*;

#[sqlx::test(migrator = "MIGRATOR")]
#[should_panic(expected = "WATCH_REQUIRED: EMPLOYMENT_INSURANCE_EMPLOYEE 2027-01-01")]
async fn an_empty_watch_list_cannot_hide_a_provisional_rate(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    coverage_gaps(
        &mut conn,
        date!(2026 - 11 - 01),
        COVERAGE_HORIZON_DAYS,
        WAIVERS,
        &[],
    )
    .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
#[should_panic(expected = "WATCH_REQUIRED: LONG_TERM_CARE_TOTAL 2027-01-01")]
async fn every_provisional_row_needs_its_own_watch(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    let others: Vec<Obligation> = WATCHES
        .iter()
        .filter(|w| w.code != "LONG_TERM_CARE_TOTAL")
        .copied()
        .collect();
    coverage_gaps(
        &mut conn,
        date!(2026 - 12 - 24),
        COVERAGE_HORIZON_DAYS,
        WAIVERS,
        &others,
    )
    .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
#[should_panic(expected = "WATCH_TOO_LONG: EMPLOYMENT_INSURANCE_EMPLOYEE 2027-01-01")]
async fn a_watch_cannot_outlast_its_fixed_bound(pool: PgPool) {
    let mut conn = pool.acquire().await.unwrap();
    let mut watches = WATCHES.to_vec();
    for watch in &mut watches {
        if watch.code == "EMPLOYMENT_INSURANCE_EMPLOYEE" {
            watch.expires_on = watch.from + Duration::days(MAX_WATCH_DAYS_AFTER_FROM + 1);
        }
    }
    coverage_gaps(
        &mut conn,
        date!(2026 - 11 - 01),
        COVERAGE_HORIZON_DAYS,
        WAIVERS,
        &watches,
    )
    .await;
}

async fn insert_revision(conn: &mut PgConnection, code: &str, revision: i16, provisional: bool) {
    sqlx::query(
        "INSERT INTO payroll_statutory_rate_provenance (country_code, code, effective_from, \
         revision, provisional_override, instrument_ko, article_ko, promulgation_ko, enforced_on, \
         source_url, retrieved_on, retrieved_text_ko, provenance_ko) \
         VALUES ('KR', $1, '2027-01-01', $2, $3, '시험 법령', '시험 조문', '시험 공포번호', \
         '2026-12-01', 'https://www.law.go.kr/test', '2026-12-11', '시험 본문', '시험 개정')",
    )
    .bind(code)
    .bind(revision)
    .bind(provisional)
    .execute(conn)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "MIGRATOR")]
#[should_panic(expected = "WATCH_REQUIRED: NATIONAL_PENSION_EMPLOYEE 2027-01-01")]
async fn a_revision_can_mark_a_promulgated_row_provisional(pool: PgPool) {
    let mut tx = pool.begin().await.unwrap();
    insert_revision(&mut tx, "NATIONAL_PENSION_EMPLOYEE", 1, true).await;
    coverage_gaps(
        &mut tx,
        date!(2026 - 12 - 24),
        COVERAGE_HORIZON_DAYS,
        WAIVERS,
        WATCHES,
    )
    .await;
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn the_latest_revision_settles_a_row_and_retires_its_watch(pool: PgPool) {
    let mut tx = pool.begin().await.unwrap();
    // Revision 1 keeps the base row's provisional status; revision 2 settles it.
    insert_revision(&mut tx, "LONG_TERM_CARE_TOTAL", 1, true).await;
    let today = date!(2026 - 12 - 24);
    let gaps = coverage_gaps(&mut tx, today, COVERAGE_HORIZON_DAYS, WAIVERS, WATCHES).await;
    assert!(gaps.is_empty(), "{gaps:#?}");
    insert_revision(&mut tx, "LONG_TERM_CARE_TOTAL", 2, false).await;
    let gaps = coverage_gaps(&mut tx, today, COVERAGE_HORIZON_DAYS, WAIVERS, WATCHES).await;
    assert_eq!(
        gaps,
        [(
            "LONG_TERM_CARE_TOTAL".to_owned(),
            date!(2027 - 01 - 01),
            "WATCH_NOT_PROVISIONAL".to_owned()
        )]
    );
    let others: Vec<Obligation> = WATCHES
        .iter()
        .filter(|w| w.code != "LONG_TERM_CARE_TOTAL")
        .copied()
        .collect();
    let gaps = coverage_gaps(&mut tx, today, COVERAGE_HORIZON_DAYS, WAIVERS, &others).await;
    assert!(gaps.is_empty(), "{gaps:#?}");
}

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_watch_does_not_excuse_a_missing_row(pool: PgPool) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM payroll_statutory_rates WHERE code = 'EMPLOYMENT_INSURANCE_EMPLOYEE' AND effective_from = '2027-01-01'")
        .execute(&mut *tx).await.unwrap();
    let gaps = coverage_gaps(
        &mut tx,
        date!(2026 - 11 - 01),
        COVERAGE_HORIZON_DAYS,
        WAIVERS,
        WATCHES,
    )
    .await;
    let day = date!(2027 - 01 - 01);
    for reason in ["COVERAGE_COUNT=0", "WATCH_NOT_PROVISIONAL"] {
        assert!(
            gaps.iter()
                .any(|g| g.0 == "EMPLOYMENT_INSURANCE_EMPLOYEE" && g.1 == day && g.2 == reason),
            "{reason}: {gaps:#?}"
        );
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
    for obligation in WAIVERS.iter().chain(WATCHES) {
        let gaps = coverage_gaps(
            &mut conn,
            obligation.expires_on,
            COVERAGE_HORIZON_DAYS,
            WAIVERS,
            WATCHES,
        )
        .await;
        assert!(gaps.iter().any(|g| g.0 == obligation.code
            && g.1 == obligation.expires_on
            && g.2.starts_with("EXPIRED:")));
    }
    // A waiver excuses missing days only until it expires, which is before they begin.
    let waiver = Obligation {
        code: "MINIMUM_WAGE",
        from: date!(2027 - 01 - 01),
        reason: "시험 유예",
        watch_url: "https://www.law.go.kr/test",
        expires_on: date!(2026 - 12 - 24),
    };
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("DELETE FROM payroll_statutory_rates WHERE code = 'MINIMUM_WAGE' AND effective_from = '2027-01-01'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let waived = coverage_gaps(
        &mut tx,
        date!(2026 - 11 - 01),
        COVERAGE_HORIZON_DAYS,
        &[waiver],
        WATCHES,
    )
    .await;
    assert!(waived.is_empty(), "{waived:#?}");
    let expired = coverage_gaps(
        &mut tx,
        waiver.expires_on,
        COVERAGE_HORIZON_DAYS,
        &[waiver],
        WATCHES,
    )
    .await;
    assert!(
        expired.iter().any(|g| g.0 == "MINIMUM_WAGE"
            && g.1 == waiver.expires_on
            && g.2.starts_with("EXPIRED:"))
    );
    assert!(
        expired
            .iter()
            .any(|g| g.0 == "MINIMUM_WAGE" && g.1 == waiver.from && g.2 == "COVERAGE_COUNT=0")
    );
    tx.rollback().await.unwrap();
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

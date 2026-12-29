// SPDX-License-Identifier: LicenseRef-Proprietary
//! A confirmed overtime review stands for the hours it was confirmed at: a new close that
//! changes them opens it again at the new hours, and nothing else does.
use super::*;
use console_payroll_adapter_postgres::approval_steps::load_payroll_decision_version_in_tx;
use console_payroll_adapter_postgres::lifecycle::{
    exception_counts_in_tx, resolve_exceptions_in_tx,
};

/// A new close of `previous`'s month whose first day holds `overtime` minutes.
async fn overtime_close(
    pool: &PgPool,
    f: &Fixture,
    employee: Uuid,
    previous: Uuid,
    overtime: i64,
) -> Uuid {
    let snapshot = closed_again(pool, f.org, previous).await;
    closed_days(pool, f.org, snapshot, employee, JUNE).await;
    overtime_on(pool, snapshot, overtime).await;
    snapshot
}

async fn overtime_on(pool: &PgPool, snapshot: Uuid, minutes: i64) {
    sqlx::query(
        "UPDATE attendance_close_snapshot_days SET overtime = $2 / 3 + CASE work_date WHEN $3 THEN $2 % 3 ELSE 0 END \
         WHERE snapshot_id = $1 AND work_date BETWEEN $3 AND $3 + 2",
    )
    .bind(snapshot)
    .bind(minutes)
    .bind(JUNE.0)
    .execute(pool)
    .await
    .unwrap();
}

/// A closed June run of one member with `minutes` of overtime, and the snapshot it read.
async fn overtime_run(pool: &PgPool, minutes: i64) -> (Fixture, Uuid, Uuid) {
    let (f, le, site) = single_group_run(pool, "REGULAR").await;
    let person = member(pool, &f, "member", (le, site)).await;
    let first = closed_month(pool, f.org, JUNE.0, JUNE.1).await;
    closed_days(pool, f.org, first, person, JUNE).await;
    overtime_on(pool, first, minutes).await;
    assert_eq!(close(pool, &f).await, Ok(()));
    (f, person, first)
}

/// Recalculates: the exceptions it raised, and the review's status, minutes and summary.
async fn review(pool: &PgPool, run: Uuid) -> (i64, String, Option<i64>, String) {
    let mut tx = pool.begin().await.unwrap();
    let raised = calculate_run_in_tx(&mut tx, run)
        .await
        .unwrap()
        .exceptions_created;
    tx.commit().await.unwrap();
    let (status, minutes, summary) = sqlx::query_as(
        "SELECT status, (detail->>'overtime_minutes')::bigint, summary_ko FROM payroll_run_exceptions \
         WHERE run_id = $1 AND kind = 'OVERTIME_ALLOWANCE'",
    )
    .bind(run)
    .fetch_one(pool)
    .await
    .unwrap();
    (raised, status, minutes, summary)
}

async fn confirm(pool: &PgPool, f: &Fixture) {
    let actor = user(pool, f.org).await;
    let id: Uuid = sqlx::query_scalar("SELECT id FROM payroll_run_exceptions WHERE run_id = $1")
        .bind(f.run)
        .fetch_one(pool)
        .await
        .unwrap();
    let mut tx = pool.begin().await.unwrap();
    let version = load_payroll_decision_version_in_tx(&mut tx, f.org, f.run)
        .await
        .unwrap()
        .unwrap();
    resolve_exceptions_in_tx(
        &mut tx,
        f.run,
        [id],
        actor,
        "CONFIRM",
        Some("Agreed"),
        &version,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_confirmed_overtime_review_opens_again_only_when_its_hours_change(pool: PgPool) {
    let (f, person, first) = overtime_run(&pool, 600).await;
    let (raised, status, minutes, summary) = review(&pool, f.run).await;
    assert_eq!((raised, status.as_str(), minutes), (1, "OPEN", Some(600)));
    assert!(summary.ends_with("(10.0 h)"), "{summary}");

    // Nothing changed, nor does a close taken again with the same hours change it.
    confirm(&pool, &f).await;
    let same = overtime_close(&pool, &f, person, first, 600).await;
    for _ in 0..2 {
        let (raised, status, ..) = review(&pool, f.run).await;
        assert_eq!((raised, status.as_str()), (0, "CONFIRMED"));
    }

    // From 10 to 30 hours, and then by two minutes, which the tenths of an hour do not show.
    let more = overtime_close(&pool, &f, person, same, 1800).await;
    let (raised, status, minutes, summary) = review(&pool, f.run).await;
    assert_eq!((raised, status.as_str(), minutes), (1, "OPEN", Some(1800)));
    assert!(summary.ends_with("(30.0 h)"), "{summary}");
    confirm(&pool, &f).await;
    overtime_close(&pool, &f, person, more, 1802).await;
    let (raised, status, minutes, _) = review(&pool, f.run).await;
    assert_eq!((raised, status.as_str(), minutes), (1, "OPEN", Some(1802)));
}

/// Replaces the review's detail, and settles it as `status`.
async fn decided(pool: &PgPool, f: &Fixture, detail: serde_json::Value, status: &str) {
    let actor = user(pool, f.org).await;
    sqlx::query(
        "UPDATE payroll_run_exceptions SET detail = $2, status = $3, summary_ko = 'decided', resolved_by = $4, \
           resolved_at = now(), resolved_reason = 'Agreed' WHERE run_id = $1",
    )
    .bind(f.run)
    .bind(detail)
    .bind(status)
    .bind(actor)
    .execute(pool)
    .await
    .unwrap();
}

/// The previous release recorded the hours alone, to the two decimals the line keeps. A review
/// decided there stays decided at the same hours, and opens again at others.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_review_the_previous_release_recorded_opens_again_only_when_its_hours_changed(
    pool: PgPool,
) {
    let (f, person, mut snapshot) = overtime_run(&pool, 600).await;
    review(&pool, f.run).await;
    // 620 minutes are 10.33 hours there, and 10.3 in tenths.
    for (minutes, hours, expected) in [
        (600, "10.0", (0, "CONFIRMED")),
        (620, "10.33", (0, "CONFIRMED")),
        (1800, "10.0", (1, "OPEN")),
    ] {
        snapshot = overtime_close(&pool, &f, person, snapshot, minutes).await;
        let old = format!(r#"{{"overtime_hours": {hours}, "requires_itemization": false}}"#);
        decided(&pool, &f, serde_json::from_str(&old).unwrap(), "CONFIRMED").await;
        let (raised, status, recorded, summary) = review(&pool, f.run).await;
        assert_eq!((raised, status.as_str()), expected, "{minutes}");
        assert_eq!(recorded, Some(minutes));
        if status == "OPEN" {
            assert!(summary.ends_with("(30.0 h)"), "{summary}");
        }
        assert_eq!(review(&pool, f.run).await.0, 0);
    }
}

/// Nor did it say that nobody had approved some of the time: a review decided there asks once more
/// where some is open, at the same hours too.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_review_the_previous_release_recorded_asks_once_about_time_nobody_approved(pool: PgPool) {
    let (f, _, snapshot) = overtime_run(&pool, 600).await;
    open_on(&pool, snapshot, 0, 480).await;
    review(&pool, f.run).await;
    let old = serde_json::json!({ "overtime_hours": 10.0, "requires_itemization": false });
    decided(&pool, &f, old, "CONFIRMED").await;
    let (raised, status, ..) = review(&pool, f.run).await;
    assert_eq!((raised, status.as_str()), (1, "OPEN"));
    confirm(&pool, &f).await;
    assert_eq!(review(&pool, f.run).await.0, 0);
}

/// A review raised for disputed time alone, or whose dispute was since settled, was decided on
/// no hours: overtime on the line opens it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_review_decided_on_no_hours_opens_when_the_line_has_overtime(pool: PgPool) {
    let (f, ..) = overtime_run(&pool, 1800).await;
    review(&pool, f.run).await;
    for detail in [
        serde_json::json!({ "attendance_holds": [{ "entry_id": "held" }] }),
        serde_json::json!({ "declared_holds": [{ "entry_id": "held" }] }),
        serde_json::json!({}),
    ] {
        for status in ["CONFIRMED", "HELD"] {
            decided(&pool, &f, detail.clone(), status).await;
            let (raised, now, minutes, summary) = review(&pool, f.run).await;
            assert_eq!(
                (raised, now.as_str(), minutes),
                (1, "OPEN", Some(1800)),
                "{detail} {status}"
            );
            assert!(summary.ends_with("(30.0 h)"), "{summary}");
        }
    }
}

/// Hours that fall to none open the review again too, once. A review of disputed time that
/// recorded no hours stays decided on a line without overtime.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_review_opens_again_when_the_overtime_falls_to_none(pool: PgPool) {
    let (f, person, first) = overtime_run(&pool, 600).await;
    review(&pool, f.run).await;
    confirm(&pool, &f).await;
    overtime_close(&pool, &f, person, first, 0).await;
    let (raised, status, minutes, summary) = review(&pool, f.run).await;
    assert_eq!((raised, status.as_str(), minutes), (1, "OPEN", Some(0)));
    assert!(!summary.contains(" h)"), "{summary}");
    confirm(&pool, &f).await;
    assert_eq!(review(&pool, f.run).await.0, 0);
    let held = serde_json::json!({ "attendance_holds": [{ "entry_id": "held" }] });
    decided(&pool, &f, held, "HELD").await;
    let (raised, status, ..) = review(&pool, f.run).await;
    assert_eq!((raised, status.as_str()), (0, "HELD"));

    // The register once paid overtime that it did not itemize, for someone without hours.
    let to_itemize = serde_json::json!({ "overtime_hours": null, "requires_itemization": true });
    decided(&pool, &f, to_itemize, "HELD").await;
    let (raised, status, ..) = review(&pool, f.run).await;
    assert_eq!((raised, status.as_str()), (1, "OPEN"));
    confirm(&pool, &f).await;
}

/// Minutes closed without an approval, all on the month's first day or so many days after it.
async fn open_on(pool: &PgPool, snapshot: Uuid, after: i32, minutes: i32) {
    sqlx::query(
        "UPDATE attendance_close_snapshot_days SET excess_open_minutes = $2 WHERE snapshot_id = $1 AND work_date = $3 + $4",
    )
    .bind(snapshot)
    .bind(minutes)
    .bind(JUNE.0)
    .bind(after)
    .execute(pool)
    .await
    .unwrap();
}

/// The review says how much of the time was closed without an approval. More of it on any day asks
/// again, less does not, and time on a holiday asks where there is no overtime at all. Once that is
/// approved the review is about nothing and counts no more, however often the run is calculated.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_review_names_the_time_closed_without_an_approval(pool: PgPool) {
    let (f, person, mut snapshot) = overtime_run(&pool, 600).await;
    let open = async || -> Option<i64> {
        sqlx::query_scalar(
            "SELECT (detail->>'overtime_open_minutes')::bigint FROM payroll_run_exceptions WHERE run_id = $1",
        )
        .bind(f.run)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    open_on(&pool, snapshot, 0, 120).await;
    assert_eq!(review(&pool, f.run).await.0, 1);
    assert_eq!(open().await, Some(120));
    let counted = async || {
        let mut tx = pool.begin().await.unwrap();
        exception_counts_in_tx(&mut tx, f.run).await.unwrap()
    };
    confirm(&pool, &f).await;
    for (overtime, day, minutes, expected) in [
        (600, 0, 60, (0, "CONFIRMED")),
        (600, 0, 90, (1, "OPEN")),
        (0, 0, 480, (1, "OPEN")),
        (0, 0, 480, (0, "CONFIRMED")),
        (0, 8, 480, (1, "OPEN")),
        (0, 8, 0, (0, "CONFIRMED")),
        (0, 8, 0, (0, "CONFIRMED")),
    ] {
        snapshot = overtime_close(&pool, &f, person, snapshot, overtime).await;
        open_on(&pool, snapshot, day, minutes).await;
        let (raised, status, ..) = review(&pool, f.run).await;
        assert_eq!((raised, status.as_str()), expected, "{day}: {minutes}");
        let asks = overtime + i64::from(minutes) > 0;
        assert_eq!(open().await, asks.then_some(i64::from(minutes)));
        assert_eq!(counted().await, (raised, i64::from(asks)));
        if raised > 0 {
            confirm(&pool, &f).await;
        }
    }
    // Asked for the first time on a line without overtime.
    sqlx::query("DELETE FROM payroll_run_exceptions WHERE run_id = $1")
        .bind(f.run)
        .execute(&pool)
        .await
        .unwrap();
    snapshot = overtime_close(&pool, &f, person, snapshot, 0).await;
    open_on(&pool, snapshot, 0, 480).await;
    assert_eq!(review(&pool, f.run).await.0, 1);
    assert_eq!(counted().await, (1, 1));
}

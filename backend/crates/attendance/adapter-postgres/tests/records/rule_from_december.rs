// SPDX-License-Identifier: LicenseRef-Proprietary
//! Work past 40 hours a week counts from December 2026, on a company upgraded in January too: where December is still
//! open. A December that the previous release closed keeps every figure, also after it was opened and closed again.
use console_attendance_adapter_postgres::{BoardQuery, GridQuery};
use console_attendance_application::{CloseMonth, SelfAttendanceScope};
use console_attendance_domain::records::{RECOGNITION_RULE_V2, RECOGNITION_RULE_VERSION};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime, macros::date};
use uuid::Uuid;

use super::close_snapshot::{day, ensure, pending, record_month, snapshots};
use super::closed_month::unlock;
use super::own_month::{linked, read, record, unlink_hr};
use super::recognition_rule::weekly_limit_from;
use super::save::cell;
use super::support::{TestReads, World, seed};

const DECEMBER: Date = date!(2026 - 12 - 01);
const LAST: Date = date!(2026 - 12 - 31);
/// The Saturday of the week that began on Monday 30 November.
const SATURDAY: Date = date!(2026 - 12 - 05);

/// The step that moves the rule back to December.
async fn from_december(w: &World) {
    let step = include_str!(
        "../../../../platform/db/migrations/20261225150110000_weekly_hours_from_december.sql"
    );
    sqlx::raw_sql(step).execute(&w.owner).await.unwrap();
}

/// Everyone in Pyeongtaek works November and December as planned, and the first person on two Saturdays too: 48 hours
/// in the last whole week of November and in the week that ends on 6 December. The upgrade came in January.
async fn worked(owner: PgPool) -> (World, SelfAttendanceScope) {
    let (w, me) = linked(owner).await;
    unlink_hr(&w).await;
    weekly_limit_from(&w, date!(2027 - 01 - 01)).await;
    let sixth = |day| vec![cell(&w, 0, day, "9:00-17:00")];
    record_month(&w, "2026-11", sixth(date!(2026 - 11 - 28))).await;
    record_month(&w, "2026-12", sixth(SATURDAY)).await;
    (w, me)
}

async fn grid(w: &World, month: &str) -> Value {
    let query = GridQuery {
        month: month.into(),
        limit: 100,
        ..Default::default()
    };
    json!(w.store.month_grid(&w.hr(), query).await.unwrap())
}

async fn overtime(w: &World, month: &str, who: usize) -> Value {
    let grid = grid(w, month).await;
    let rows = grid["rows"].as_array().unwrap();
    let row = rows
        .iter()
        .find(|r| r["employee_id"] == json!(w.people[who]));
    row.unwrap()["totals"]["overtime_minutes"].clone()
}

/// December as every page of the attendance shows it: the month, one person's month, their own, and the days of a week.
async fn december(w: &World, me: SelfAttendanceScope) -> Vec<Value> {
    let hr = w.hr();
    let person = w
        .store
        .person_month(&hr, w.people[0], "2026-12".into())
        .await;
    let mut pages = vec![grid(w, "2026-12").await, json!(person.unwrap())];
    pages.push(json!(read(w, me, "2026-12").await));
    for back in 0..6 {
        let query = BoardQuery {
            date: Some(SATURDAY - Duration::days(back)),
            all_rows: true,
            ..Default::default()
        };
        pages.push(json!(w.store.day_board(&hr, query).await.unwrap()));
    }
    pages
}

/// December's payroll period locked for the whole company.
async fn locked(w: &World) -> Uuid {
    let lock = Uuid::new_v4();
    seed(&w.owner, format!(
        "INSERT INTO period_locks (id, org_id, domain, period_start, period_end, reason, locked_by) \
         VALUES ('{lock}', '{}', 'payroll', '{DECEMBER}', '{LAST}', 'December', '{}')", w.org, w.admin
    )).await;
    lock
}

/// Opens December, lets `change` correct it, and closes it again.
async fn reopened(w: &World, lock: Uuid, change: impl Future<Output = ()>) {
    unlock(w, lock, OffsetDateTime::now_utc() + Duration::days(1)).await;
    change.await;
    seed(
        &w.owner,
        format!("UPDATE period_locks SET relock_at = clock_timestamp() WHERE id = '{lock}'"),
    )
    .await;
}

/// December closed as the previous release closes it: the close, with the company's lock or for one workplace, and no
/// snapshot.
async fn closed_by_the_previous_release(w: &World, branch: Option<Uuid>, lock: Option<Uuid>) {
    sqlx::query(
        "INSERT INTO attendance_month_closes (org_id, month, branch_id, checks, attested_by, period_lock_id) \
         VALUES ($1, $2, $3, '{}'::jsonb, $4, $5)",
    )
    .bind(w.org)
    .bind(DECEMBER)
    .bind(branch)
    .bind(w.admin)
    .bind(lock)
    .execute(&w.owner)
    .await
    .unwrap();
}

async fn close(w: &World, branch: Uuid) {
    let close = CloseMonth {
        month: "2026-12".into(),
        branch_scope: Some(branch),
        attest: true,
    };
    w.store.close_month(&w.hr(), close).await.unwrap();
}

/// The sixth day of a week is overtime in an open December, and the Monday in November counts toward that week. November
/// keeps its figures, open as it is.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_open_december_counts_the_hours_past_forty_and_november_does_not(owner: PgPool) {
    let (w, _) = worked(owner).await;
    assert_eq!(overtime(&w, "2026-12", 0).await, 0);
    from_december(&w).await;
    assert_eq!(overtime(&w, "2026-12", 0).await, 480);
    assert_eq!(overtime(&w, "2026-11", 0).await, 0);
    assert_eq!(overtime(&w, "2026-12", 1).await, 0, "40 hours a week");

    close(&w, w.branches[0]).await;
    let frozen = [(1, RECOGNITION_RULE_V2.to_owned(), false, false)];
    assert_eq!(snapshots(&w, DECEMBER).await, frozen);
    assert_eq!(day(&w, 0, SATURDAY).await, (0, 480));
}

/// No page of a December that the previous release closed shows another figure, payroll freezes the same ones, and so it
/// stays when the month is opened, corrected and closed again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_december_closed_before_the_upgrade_keeps_every_figure(owner: PgPool) {
    let (w, me) = worked(owner).await;
    let lock = locked(&w).await;
    closed_by_the_previous_release(&w, None, Some(lock)).await;
    let before = december(&w, me).await;
    from_december(&w).await;
    assert_eq!(december(&w, me).await, before);
    assert_eq!(pending(&w, DECEMBER, LAST).await, [DECEMBER]);
    ensure(&w, DECEMBER, LAST).await;
    let first_rule = |generation, superseded| {
        (
            generation,
            RECOGNITION_RULE_VERSION.to_owned(),
            true,
            superseded,
        )
    };
    assert_eq!(snapshots(&w, DECEMBER).await, [first_rule(1, false)]);
    assert_eq!(day(&w, 0, SATURDAY).await, (480, 0));
    assert_eq!(december(&w, me).await, before);

    // Opened, one more Saturday entered, and closed again.
    let second = SATURDAY + Duration::days(7);
    reopened(&w, lock, async {
        assert_eq!(overtime(&w, "2026-12", 0).await, 0);
        record(&w, vec![cell(&w, 0, second, "9:00-17:00")]).await;
    })
    .await;
    ensure(&w, DECEMBER, LAST).await;
    let twice = [first_rule(1, true), first_rule(2, false)];
    assert_eq!(snapshots(&w, DECEMBER).await, twice);
    for saturday in [SATURDAY, second] {
        assert_eq!(day(&w, 0, saturday).await, (480, 0));
    }
    assert_eq!(overtime(&w, "2026-12", 0).await, 0);
}

/// One workplace closed before the upgrade keeps the company's whole December, open workplaces too, on its first count,
/// and for good: also after the other workplace is closed and the month is locked, opened and closed again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_closed_before_the_upgrade_holds_december_for_the_whole_company(owner: PgPool) {
    let (w, me) = worked(owner).await;
    let [open, closed] = w.branches;
    closed_by_the_previous_release(&w, Some(closed), None).await;
    let before = december(&w, me).await;
    from_december(&w).await;
    assert_eq!(december(&w, me).await, before);

    close(&w, open).await;
    assert_eq!(day(&w, 0, SATURDAY).await, (480, 0));
    let lock = locked(&w).await;
    reopened(&w, lock, async {
        assert_eq!(overtime(&w, "2026-12", 0).await, 0);
    })
    .await;
    ensure(&w, DECEMBER, LAST).await;
    assert_eq!(day(&w, 0, SATURDAY).await, (480, 0));
    let taken = snapshots(&w, DECEMBER).await;
    assert_eq!(taken.len(), 3);
    assert!(
        taken
            .iter()
            .all(|(_, rule, ..)| rule == RECOGNITION_RULE_VERSION)
    );
}

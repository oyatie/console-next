// SPDX-License-Identifier: LicenseRef-Proprietary
//! A clock-in with no clock-out is judged by the planned end of its shift, and clock times nobody
//! has recorded as a day warn before the week is over the limit: the same for the person and for
//! whoever watches the week.
use console_attendance_adapter_postgres::{BoardQuery, Folded, GridQuery, open_shift};
use console_attendance_application::CloseMonth;
use console_attendance_application::own_month::{OpenShift, OwnClock};
use console_attendance_application::{UncountedDay, Week52Tone};
use console_attendance_domain::records::Mark;
use console_kernel_core::OrgId;
use console_platform_db::with_org_conn;
use console_platform_test_support::runtime_role_pool;
use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime, macros::date};

use super::close_marks::marks as held;
use super::own_limits::own_week;
use super::own_month::{linked, on, read, record};
use super::own_uncounted::{clocks, times};
use super::save::{cell, scheduled};
use super::support::{TestReads, World, add_people, seed, today};
use super::watched_week::{monday_of, watched};

async fn open(w: &World) -> Option<OpenShift> {
    let (org, who) = (w.org, w.people[0]);
    let pool = runtime_role_pool(&w.owner).await;
    with_org_conn::<_, _, console_attendance_adapter_postgres::AttendanceStoreError>(
        &pool,
        OrgId::from_uuid(org),
        move |tx| Box::pin(async move { open_shift(tx, org, who).await }),
    )
    .await
    .unwrap()
}

fn uncounted(date: Date, mark: Mark, clock: Option<OwnClock>) -> UncountedDay {
    let clock = clock.unwrap();
    UncountedDay { date, mark, clock }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn five_long_days_nobody_recorded_warn_and_are_never_zero_hours(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let monday = date!(2026 - 10 - 12);
    let days = [0, 1, 2, 3, 4].map(|n| monday + Duration::days(n));
    let eight_to_nine = times(480, 1260, 780);
    for day in days {
        clocks(&w, 0, day, &[("CLOCK_IN", 480), ("CLOCK_OUT", 1260)]).await;
        clocks(&w, 1, day, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1020)]).await;
    }
    let row = watched(&w, w.people[0], monday).await;
    assert_eq!(row.tone, Week52Tone::Warn, "65 hours clocked");
    assert_eq!((row.current_minutes, row.clocked_minutes), (0, 3900));
    let named = days.map(|day| uncounted(day, Mark::NoRecord, eight_to_nine));
    assert_eq!(row.uncounted, named);
    let own = own_week(&w, me, monday).await;
    assert_eq!((own.tone, own.uncounted_days), (Week52Tone::Warn, 5));
    // Forty clocked hours could not take the week over, but nobody says it is safe either.
    let short = watched(&w, w.people[1], monday).await;
    assert_eq!(
        (short.tone, short.clocked_minutes),
        (Week52Tone::Unknown, 2400)
    );

    // The person's month shows the clock times where the day is entered, until a record takes them in.
    let month = async || {
        let hr = w.hr();
        let month = w.store.person_month(&hr, w.people[0], "2026-10".into());
        let days = month.await.unwrap().days;
        days.into_iter().find(|d| d.date == monday).unwrap()
    };
    assert_eq!(month().await.clock, eight_to_nine);
    record(&w, vec![cell(&w, 0, monday, "8-21")]).await;
    assert_eq!(month().await.clock, None);
    let row = watched(&w, w.people[0], monday).await;
    assert_eq!((row.clocked_minutes, row.uncounted.len()), (3120, 4));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn yesterdays_forgotten_clock_out_is_missing_today_for_both(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let yesterday = today() - Duration::days(1);
    clocks(&w, 0, yesterday, &[("CLOCK_IN", 480)]).await;
    let row = watched(&w, w.people[0], monday_of(yesterday)).await;
    let clocked_in = Some(OwnClock {
        in_minutes: Some(480),
        ..OwnClock::default()
    });
    let forgotten = uncounted(yesterday, Mark::MissingOut, clocked_in);
    assert_eq!(row.uncounted, [forgotten]);
    let own = read(&w, me, &yesterday.to_string()[..7]).await;
    assert!(on(&own, yesterday).missing_out);
    let left = OpenShift {
        work_date: yesterday,
        missing_out: true,
        over: true,
    };
    assert_eq!(open(&w).await, Some(left));

    // Recorded for them since: nothing is missing, and the next record is a clock-in.
    record(&w, vec![cell(&w, 0, yesterday, "8-17")]).await;
    let settled = OpenShift {
        missing_out: false,
        ..left
    };
    assert_eq!(open(&w).await, Some(settled));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_clock_in_is_a_shift_of_its_own_whatever_the_day_has_recorded(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let kst = OffsetDateTime::now_utc() + Duration::hours(9);
    let now = i64::from(kst.hour()) * 60 + i64::from(kst.minute());
    // Called in again a minute ago, or before midnight: long after the first clock-in of that date.
    let (day, again) = if now >= 900 {
        (today(), now - 1)
    } else {
        (today() - Duration::days(1), 1439)
    };
    let events = [("CLOCK_IN", 0), ("CLOCK_OUT", 1), ("CLOCK_IN", again)];
    clocks(&w, 0, day, &events).await;
    let at_work = OpenShift {
        work_date: day,
        missing_out: false,
        over: false,
    };
    assert_eq!(open(&w).await, Some(at_work));
    let own = read(&w, me, &day.to_string()[..7]).await;
    assert!(!on(&own, day).missing_out);

    // Their day was entered while they are still there.
    record(&w, vec![cell(&w, 0, day, "0:00-8")]).await;
    assert_eq!(open(&w).await, Some(at_work));
}

/// Work approved for the first person from 22:00 of `date` until the end of the next day, so a clock-in
/// of yesterday is under way whenever this runs.
pub(super) async fn approve_night(w: &World, date: Date) {
    let sql = format!(
        "INSERT INTO attendance_overtime_approvals (org_id,employee_id,work_date,from_minutes,to_minutes,approver_employee_id,method_code,evidence,recorded_by,recorded_at,decision_kind,decision_reason,idempotency_key,request_fingerprint) \
         VALUES ('{org}','{who}','{date}',1320,2880,'{other}','IN_APP','[]','{by}','2026-10-05T01:00:00Z','PRIOR_APPROVED','Night cover','night-cover-tonight',repeat('a',64))",
        org = w.org,
        who = w.people[0],
        other = w.people[1],
        by = w.admin
    );
    seed(&w.owner, sql).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_night_planned_past_midnight_is_still_at_work(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let yesterday = today() - Duration::days(1);
    approve_night(&w, yesterday).await;

    // Clocked in for the day shift before it: without the approval that one would have ended long ago.
    clocks(&w, 0, yesterday, &[("CLOCK_IN", 480)]).await;
    let row = watched(&w, w.people[0], monday_of(yesterday)).await;
    assert_eq!(row.uncounted[0].mark, Mark::NoRecord);
    let own = read(&w, me, &yesterday.to_string()[..7]).await;
    assert!(!on(&own, yesterday).missing_out);
    let night = OpenShift {
        work_date: yesterday,
        missing_out: false,
        over: false,
    };
    assert_eq!(open(&w).await, Some(night));
    clocks(&w, 0, yesterday, &[("CLOCK_OUT", 1441)]).await;
    assert_eq!(open(&w).await, None);
}

/// The boards and the close judge an open clock-in as the person's own month does.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_open_clock_in_is_missing_on_the_boards_only_once_its_shift_is_over(owner: PgPool) {
    let w = scheduled(owner).await;
    let yesterday = today() - Duration::days(1);
    let out = format!(
        "UPDATE employees SET org_unit_id = NULL WHERE id = '{}'",
        w.people[0]
    );
    seed(&w.owner, out).await;
    approve_night(&w, yesterday).await;
    let typed = vec![cell(&w, 0, yesterday, "22-"), cell(&w, 1, yesterday, "8-")];
    record(&w, typed).await;

    let query = BoardQuery {
        date: Some(yesterday),
        all_rows: true,
        ..Default::default()
    };
    let board = w.store.day_board(&w.hr(), query).await.unwrap();
    let l = &board.ledger;
    assert_eq!((l.pending, l.clocked_in, l.missing_out), (1, 1, 1));
    let missing = board
        .issue_groups
        .iter()
        .find(|g| g.kind == Mark::MissingOut);
    assert_eq!(missing.map(|g| g.count), Some(1));
    let group = board.groups.iter().find(|g| g.unit_id.is_some()).unwrap();
    assert_eq!((group.normal, group.marks.blocking), (0, 1));
    let marks = |who: usize| {
        let mut rows = board.groups.iter().flat_map(|g| &g.rows);
        &rows
            .find(|r| r.employee_id == w.people[who])
            .unwrap()
            .day
            .marks
    };
    assert_eq!(marks(0), &[]);
    assert_eq!(marks(1), &[Mark::MissingOut]);

    // Beside more people than one page names, each group folds those at work and says how many; their rows are read by
    // the group they stand in, also without a department.
    add_people(&w, group.workplace_id.unwrap(), None, 199).await;
    let hr = w.hr();
    let board_of = |unit_id, folded| {
        let query = BoardQuery {
            date: Some(yesterday),
            workplace_id: group.workplace_id,
            unit_id,
            folded,
            ..Default::default()
        };
        w.store.day_board(&hr, query)
    };
    let simple = board_of(None, None).await.unwrap();
    let counts: Vec<_> = simple
        .groups
        .iter()
        .map(|g| (g.unit_id, g.rows.len(), g.hidden, g.clocked_in, g.waiting))
        .collect();
    assert_eq!(counts, [(None, 199, 1, 1, 0), (group.unit_id, 1, 0, 0, 0)]);
    for (unit_id, names) in [(None, vec![w.people[0]]), (group.unit_id, vec![])] {
        let part = board_of(unit_id, Some(Folded::ClockedIn)).await.unwrap();
        assert!(part.groups.iter().all(|g| g.unit_id == unit_id));
        let rows = part.groups.iter().flat_map(|g| &g.rows);
        assert_eq!(rows.map(|r| r.employee_id).collect::<Vec<_>>(), names);
    }

    let month = yesterday.to_string()[..7].to_owned();
    let query = GridQuery {
        month: month.clone(),
        limit: 100,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    let cell = |who: usize| {
        let row = grid
            .rows
            .iter()
            .find(|r| r.employee_id == w.people[who])
            .unwrap();
        row.cells.iter().find(|c| c.date == yesterday).unwrap()
    };
    assert_eq!(cell(0).marks, []);
    assert_eq!(cell(1).marks, [Mark::MissingOut]);

    let close = CloseMonth {
        month,
        branch_scope: None,
        attest: true,
    };
    let checks = w.store.close_checks(&w.hr(), &close).await.unwrap().checks;
    assert!(held(&checks).contains(&(Some(Mark::MissingOut), false, Some("1".into()))));
    let still = checks.iter().find(|c| c.key == "still_working").unwrap();
    assert_eq!((still.ok, still.note.as_deref()), (false, Some("1")));
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whether a day clocked as scheduled after a close owes anything: only monthly pay already holds
//! it, and only on a day without leave.
use console_attendance_adapter_postgres::{GridQuery, waits_for_hr};
use console_attendance_application::records_read::{ClockDifferenceFilter, PayrollLock};
use console_attendance_domain::records::Mark;
use sqlx::PgPool;
use time::macros::date;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::after_close::{at, board, org_tx};
use super::closed_month::{lock_september, unlock};
use super::half_leave::half_day;
use super::own_month::{linked, on, read};
use super::own_uncounted::clocks;
use super::save::{cell, save};
use super::support::{TestReads, World, key, seed};

const MONDAY: Date = date!(2026 - 09 - 14);

/// The person's wage as payroll keeps it, from a date on.
pub(super) fn wage(w: &World, who: usize, kind: &str, from: Date) -> String {
    format!(
        "INSERT INTO employee_contract_wages (org_id, employee_id, effective_from, wage_kind, amount_won, monthly_standard_hours, created_by) \
         VALUES ('{}', '{}', '{from}', '{kind}', 12000, 209, '{}');",
        w.org, w.people[who], w.admin
    )
}

/// Everyone paid by the month, so that a day clocked as scheduled owes nothing.
pub(super) async fn paid_monthly(w: &World) {
    let from = date!(2026 - 01 - 01);
    let wages = (0..w.people.len()).map(|who| wage(w, who, "MONTHLY", from));
    seed(&w.owner, wages.collect()).await;
}

/// A contract of the first person's over September; `before` is the unit of the one it replaces.
fn contract(w: &World, unit: &str, before: Option<&str>) -> String {
    let old = before.map_or("NULL".into(), |unit| {
        format!("(SELECT id FROM employee_contracts WHERE pay_unit = '{unit}')")
    });
    format!(
        "INSERT INTO employee_contracts (org_id, employee_id, command_id, kind, start_date, wage_won, pay_unit, supersedes_id, created_by) \
         VALUES ('{}', '{}', gen_random_uuid(), 'OPEN_ENDED', '2026-09-01', 12000, '{unit}', {old}, '{}')",
        w.org, w.people[0], w.admin
    )
}

/// September under a payroll lock from the first of these days.
async fn locked(w: &World) -> Uuid {
    let lock = lock_september(w).await;
    let locked = at(MONDAY, 0);
    let sql = format!("UPDATE period_locks SET locked_at='{locked}' WHERE id='{lock}'");
    seed(&w.owner, sql).await;
    lock
}

/// Clocks the first person in and out as scheduled on the days after a close.
pub(super) async fn as_scheduled(w: &World, days: i64) {
    let lock = locked(w).await;
    let close = format!(
        "INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id) \
         VALUES ('{}', '2026-09-01', '{{}}', '{}', '{lock}')",
        w.org, w.admin
    );
    seed(&w.owner, close).await;
    for n in 0..days {
        let day = MONDAY + Duration::days(n);
        clocks(w, 0, day, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    }
}

/// Whether HR is asked for each marked day, and whether it still says "no record".
async fn asked(w: &World) -> Vec<(bool, bool)> {
    let (grid, marked) = board(w).await;
    let row = grid.rows.iter().find(|r| r.employee_id == w.people[0]);
    let marks = |day| {
        let cell = row.unwrap().cells.iter().find(|c| c.date == day);
        cell.unwrap().marks.contains(&Mark::NoRecord)
    };
    let days = marked
        .into_iter()
        .map(|(_, day, late)| (late.owed, marks(day)));
    days.collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_as_scheduled_owes_nothing_only_to_monthly_pay(owner: PgPool) {
    let (w, me) = linked(owner).await;
    as_scheduled(&w, 1).await;
    let profile = format!(
        "INSERT INTO employee_employment_profiles (org_id, employee_id, base_pay_won, pay_unit, idempotency_key, request_hash, created_by) \
         VALUES ('{}', '{}', 12000, 'ANNUAL', 'profile', repeat('a', 64), '{}')",
        w.org, w.people[0], w.admin
    );
    // Each says more than the one before it.
    let steps = [
        ("nothing says", String::new(), true),
        ("a profile by the year", profile, false),
        ("a contract by the day", contract(&w, "DAILY", None), true),
        (
            "its correction by the month",
            contract(&w, "MONTHLY", Some("DAILY")),
            false,
        ),
        (
            "a wage record by the hour",
            wage(&w, 0, "HOURLY", date!(2026 - 09 - 01)),
            true,
        ),
        (
            "one by the month since",
            wage(&w, 0, "MONTHLY", MONDAY),
            false,
        ),
        (
            "one by the hour from the next day",
            wage(&w, 0, "HOURLY", date!(2026 - 09 - 15)),
            false,
        ),
    ];
    for (name, sql, owed) in steps {
        seed(&w.owner, sql).await;
        assert_eq!(asked(&w).await, [(owed, owed)], "HR's mark: {name}");
        let own = read(&w, me, "2026-09").await;
        assert_eq!(
            on(&own, MONDAY).waits_for_hr,
            owed,
            "the person's page: {name}"
        );
        let mut tx = org_tx(&w).await;
        let pressed = at(MONDAY, 1080) + Duration::seconds(30);
        let receipt = waits_for_hr(&mut tx, w.org, w.people[0], pressed).await;
        assert_eq!(receipt.unwrap(), owed, "the receipt: {name}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_with_leave_or_paid_by_the_hour_is_owed_beside_monthly_days(owner: PgPool) {
    let (w, _) = linked(owner).await;
    as_scheduled(&w, 4).await;
    let day = |n| MONDAY + Duration::days(n);
    clocks(&w, 0, day(4), &[("CLOCK_IN", 540), ("CLOCK_OUT", 840)]).await;
    let (org, admin, person) = (w.org, w.admin, w.people[0]);
    let leave = day(1);
    let sql = format!(
        "{} {} INSERT INTO leave_requests (org_id,branch_id,requester_user_id,subject_employee_id,leave_type,days,start_date,end_date,status,decided_by,decided_at,charge_state,charge_review_reasons,charge_units) \
         VALUES ('{org}','{}',gen_random_uuid(),'{person}','annual',1,'{leave}','{leave}','approved','{admin}',statement_timestamp(),'legacy_unverified',ARRAY[]::TEXT[],1); \
         INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,from_status,to_status,effective_date,leave_type,comment,created_by,state) VALUES \
         ('{org}','{person}','LEAVE_OF_ABSENCE','ACTIVE','ON_LEAVE','{}','PERSONAL','leave','{admin}','APPLIED'), \
         ('{org}','{person}','RETURN_FROM_LEAVE','ON_LEAVE','ACTIVE','{}',NULL,'return','{admin}','APPLIED');",
        wage(&w, 0, "MONTHLY", day(-7)),
        wage(&w, 0, "HOURLY", day(4)),
        w.branches[0],
        day(3),
        day(4),
    );
    seed(&w.owner, sql).await;
    half_day(&w, day(2), "am", "approved").await;
    half_day(&w, day(4), "pm", "approved").await;
    let marked = board(&w).await.1.into_iter();
    let marked = marked.map(|(_, _, late)| {
        assert_eq!(
            late.short_minutes, None,
            "leave is no part of what is short"
        );
        (late.owed, late.left_out_minutes.unwrap())
    });
    assert_eq!(
        marked.collect::<Vec<_>>(),
        [
            (false, 0),
            (true, 480),
            (true, 240),
            (true, 480),
            (true, 240)
        ],
        "a day of work, annual leave, half a day, a leave of absence, the first by the hour and half of it off"
    );
}

/// A payroll lock alone leaves the attendance month open: the summary says that it is there.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_people_behind_each_count_are_found_beside_everybody(owner: PgPool) {
    let (w, _) = linked(owner).await;
    paid_monthly(&w).await;
    clocks(&w, 0, MONDAY, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1260)]).await;
    clocks(&w, 1, MONDAY, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    let lock = locked(&w).await;
    for in_force in [true, false] {
        for (clock_difference, people) in [
            (None, 3),
            (Some(ClockDifferenceFilter::Owed), 1),
            (Some(ClockDifferenceFilter::AsScheduled), 1),
        ] {
            let query = GridQuery {
                month: "2026-09".into(),
                limit: 1,
                clock_difference,
                ..Default::default()
            };
            let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
            let summary = grid.summary.unwrap();
            assert_eq!(grid.people_total, people);
            assert!(grid.rows[0].month_state.takes_writes());
            let found = (grid.rows[0].employee_id, grid.next_cursor.is_some());
            match clock_difference {
                Some(ClockDifferenceFilter::Owed) => assert_eq!(found, (w.people[0], false)),
                Some(ClockDifferenceFilter::AsScheduled) => assert_eq!(found, (w.people[1], false)),
                None => assert!(found.1),
            }
            assert_eq!(
                (
                    summary.clock_difference_people,
                    summary.clock_difference_days
                ),
                (1, 1)
            );
            assert_eq!(summary.clock_difference_as_scheduled_days, 1);
            let lock = summary.clock_difference_payroll_lock;
            assert_eq!(lock.is_some_and(|lock| lock.whole_month), in_force);
        }
        if in_force {
            unlock(&w, lock, OffsetDateTime::now_utc() + Duration::hours(1)).await;
        }
    }
}

/// A colleague decides a day of the person that a page ended with: the next page goes on after them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_next_page_goes_on_after_somebody_no_longer_asked_for(owner: PgPool) {
    let (w, _) = linked(owner).await;
    locked(&w).await;
    for who in 0..3 {
        clocks(&w, who, MONDAY, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    }
    let page = async |cursor| {
        let query = GridQuery {
            month: "2026-09".into(),
            limit: 2,
            clock_difference: Some(ClockDifferenceFilter::Owed),
            cursor,
            ..Default::default()
        };
        let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
        let people = grid.rows.iter().map(|row| row.employee_id);
        (people.collect::<Vec<_>>(), grid.people_total)
    };
    let (first, total) = page(None).await;
    assert_eq!((first.len(), total), (2, 3));
    let last = w.people.iter().position(|id| *id == first[1]).unwrap();
    seed(&w.owner, wage(&w, last, "MONTHLY", MONDAY)).await;
    let (rest, total) = page(Some(first[1])).await;
    assert_eq!((rest.len(), total), (1, 2));
    assert!(!first.contains(&rest[0]), "nobody comes twice");
}

/// The month's payroll may be locked for a part of the company or of the month only, and a pay
/// group with its own access is not named to whoever reads attendance.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payroll_lock_says_whose_payroll_it_locks(owner: PgPool) {
    let (w, _) = linked(owner).await;
    clocks(&w, 0, MONDAY, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1080)]).await;
    let lock = locked(&w).await;
    let group = "INSERT INTO pay_groups (org_id, id, legal_entity_id, name, pay_date_rule, base_period, \
           variable_period, proration, channel, sensitive) \
         SELECT a.org_id, gen_random_uuid(), a.legal_entity_id, 'Office', \
           '{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}', \
           '{\"start_day\":\"FIRST\",\"month_offset\":0}', '{\"start_day\":\"FIRST\",\"month_offset\":0}', \
           'CALENDAR_DAYS', 'ATTESTATION_ONLY', false \
         FROM employment_assignments a WHERE a.superseded_at IS NULL LIMIT 1";
    let of_the_group = format!(
        "{group}; UPDATE period_locks SET pay_group_id = (SELECT id FROM pay_groups) WHERE id = '{lock}'"
    );
    let steps = [
        ("SELECT 1", true, vec![]),
        (
            "UPDATE period_locks SET period_end = '2026-09-20'",
            false,
            vec![],
        ),
        (&of_the_group, false, vec!["Office".to_owned()]),
        ("UPDATE pay_groups SET sensitive = true", false, vec![]),
    ];
    for (step, whole_month, pay_groups) in steps {
        seed(&w.owner, step.to_owned()).await;
        let found = board(&w)
            .await
            .0
            .summary
            .unwrap()
            .clock_difference_payroll_lock;
        let expected = PayrollLock {
            whole_month,
            pay_groups,
        };
        assert_eq!(found, Some(expected), "after {step}");
    }

    // The attendance month is open, so the day is settled by recording it, for the whole company too.
    let whole = "UPDATE period_locks SET pay_group_id = NULL, period_end = '2026-09-30'";
    seed(&w.owner, whole.to_owned()).await;
    assert_eq!(board(&w).await.1.len(), 1);
    let (hr, key) = (w.hr(), key());
    let recorded = save(vec![cell(&w, 0, MONDAY, "=")]);
    let saved = w.store.save_entries(&hr, &key, recorded).await;
    saved.unwrap();
    let (grid, marked) = board(&w).await;
    let lock = grid.summary.unwrap().clock_difference_payroll_lock;
    assert_eq!((marked, lock), (vec![], None));
}

use time::Date;
use time::macros::{date, datetime};
use uuid::Uuid;

use super::{LockWindow, MonthClose, MonthState, strictest};

const SEP: Date = date!(2026 - 09 - 01);
const B1: Uuid = Uuid::from_u128(1);
const B2: Uuid = Uuid::from_u128(2);

/// The lock of a pay group whose company has `branch`, or of everyone.
fn lock(branch: Option<Uuid>, start: Date, end: Date, in_force: bool) -> LockWindow {
    LockWindow {
        lock_id: Uuid::nil(),
        start,
        end,
        branch,
        in_force,
        relock_at: (!in_force).then_some(datetime!(2026-10-20 09:00 UTC)),
    }
}

/// Over the last half of September.
fn half(branch: Uuid, in_force: bool) -> LockWindow {
    let (start, end) = (date!(2026 - 09 - 16), date!(2026 - 09 - 30));
    lock(Some(branch), start, end, in_force)
}

fn state(closed: &[Uuid], windows: &[LockWindow]) -> MonthState {
    let of = |b: &Uuid| MonthClose {
        month: SEP,
        branch: Some(*b),
    };
    let closes: Vec<_> = closed.iter().map(of).collect();
    strictest(SEP, &[Some(B1)], &closes, windows)
}

#[test]
fn only_a_pay_group_of_the_workplaces_own_company_locks_days_of_its_closed_month() {
    let own = |start, end| lock(Some(B1), start, end, true);
    let (august, october) = (date!(2026 - 08 - 31), date!(2026 - 10 - 01));
    for (case, windows, no_period_lock) in [
        ("no lock", vec![], true),
        ("in force", vec![half(B1, true)], false),
        ("unlocked", vec![half(B1, false)], true),
        (
            "one of two unlocked",
            vec![half(B1, false), half(B1, true)],
            false,
        ),
        ("another company's", vec![half(B2, true)], true),
        (
            "ends the day before",
            vec![own(date!(2026 - 08 - 01), august)],
            true,
        ),
        (
            "ends on the 1st",
            vec![own(date!(2026 - 08 - 02), SEP)],
            false,
        ),
        (
            "starts on the last day",
            vec![own(date!(2026 - 09 - 30), october)],
            false,
        ),
        (
            "starts on the 1st of the next month",
            vec![own(october, date!(2026 - 10 - 31))],
            true,
        ),
    ] {
        let expected = MonthState::Closed {
            lock_id: None,
            no_period_lock,
        };
        assert_eq!(state(&[B1], &windows), expected, "{case}");
    }
}

#[test]
fn a_pay_groups_lock_neither_closes_nor_reopens_a_month() {
    assert_eq!(state(&[], &[half(B1, true)]), MonthState::Open);
    let everyone = lock(None, SEP, date!(2026 - 09 - 30), false);
    let reopened = state(&[B1], &[half(B1, true), everyone]);
    assert!(matches!(reopened, MonthState::Reopened { .. }));
}

#[test]
fn a_month_at_two_workplaces_has_no_lock_only_where_neither_has_one() {
    let closes = [B1, B2].map(|b| MonthClose {
        month: SEP,
        branch: Some(b),
    });
    for branches in [[Some(B1), Some(B2)], [Some(B2), Some(B1)]] {
        let state = strictest(SEP, &branches, &closes, &[half(B2, true)]);
        let expected = MonthState::Closed {
            lock_id: None,
            no_period_lock: false,
        };
        assert_eq!(state, expected);
    }
}

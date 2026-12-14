// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_entity_domain::head_appointments::{
    HeadRole, is_active_on, validate_appointment, validate_end_date,
};
use time::{Date, Month};
use uuid::Uuid;

fn d(y: i32, m: u8, day: u8) -> Date {
    Date::from_calendar_date(y, Month::try_from(m).unwrap(), day).unwrap()
}

#[test]
fn acting_head_without_valid_to_is_rejected() {
    let err = validate_appointment(
        HeadRole::Acting,
        Some("2026-05-01"),
        None,
        None,
        None,
        d(2026, 5, 1),
    )
    .unwrap_err();
    assert!(
        err.fields
            .iter()
            .any(|f| f.field == "valid_to" && f.code == "acting_head_requires_end_date")
    );
}

#[test]
fn acting_head_with_valid_to_is_accepted() {
    let ok = validate_appointment(
        HeadRole::Acting,
        Some("2026-05-01"),
        Some("2026-05-31"),
        Some(Uuid::from_u128(1)),
        Some("Parental leave cover"),
        d(2026, 5, 1),
    )
    .unwrap();
    assert_eq!(ok.valid_from, d(2026, 5, 1));
    assert_eq!(ok.valid_to, Some(d(2026, 5, 31)));
    assert_eq!(ok.note.as_deref(), Some("Parental leave cover"));
}

#[test]
fn valid_to_before_valid_from_is_rejected() {
    let err = validate_appointment(
        HeadRole::CoHead,
        Some("2026-06-10"),
        Some("2026-06-09"),
        None,
        None,
        d(2026, 6, 1),
    )
    .unwrap_err();
    assert!(
        err.fields
            .iter()
            .any(|f| f.field == "valid_to" && f.code == "valid_to_before_valid_from")
    );
}

#[test]
fn acting_for_is_rejected_for_non_acting_roles() {
    let err = validate_appointment(
        HeadRole::CoHead,
        Some("2026-06-01"),
        None,
        Some(Uuid::from_u128(2)),
        None,
        d(2026, 6, 1),
    )
    .unwrap_err();
    assert!(
        err.fields
            .iter()
            .any(|f| f.field == "acting_for_appointment_id" && f.code == "only_for_acting_head")
    );
}

#[test]
fn active_on_filters_primary_co_head_acting_and_superseded_windows() {
    assert!(!is_active_on(d(2026, 1, 10), None, None, d(2026, 1, 9)));
    assert!(is_active_on(d(2026, 1, 10), None, None, d(2026, 1, 10)));
    assert!(!is_active_on(
        d(2026, 3, 1),
        Some(d(2026, 3, 15)),
        None,
        d(2026, 2, 28)
    ));
    assert!(is_active_on(
        d(2026, 3, 1),
        Some(d(2026, 3, 15)),
        None,
        d(2026, 3, 15)
    ));
    assert!(!is_active_on(
        d(2026, 3, 1),
        Some(d(2026, 3, 15)),
        None,
        d(2026, 3, 16)
    ));
    assert!(is_active_on(
        d(2026, 1, 1),
        Some(d(2026, 5, 31)),
        Some(d(2026, 6, 1)),
        d(2026, 5, 31)
    ));
    assert!(!is_active_on(
        d(2026, 1, 1),
        Some(d(2026, 5, 31)),
        Some(d(2026, 6, 1)),
        d(2026, 6, 1)
    ));
    assert!(!is_active_on(
        d(2026, 6, 1),
        Some(d(2026, 6, 1)),
        Some(d(2026, 6, 1)),
        d(2026, 6, 1)
    ));
}

#[test]
fn active_as_of_priority_covers_primary_co_head_and_acting_windows() {
    let primary = (HeadRole::Primary, d(2026, 1, 1), None, None);
    let co_head = (HeadRole::CoHead, d(2026, 2, 1), Some(d(2026, 8, 31)), None);
    let acting = (HeadRole::Acting, d(2026, 3, 1), Some(d(2026, 3, 15)), None);
    let all = [primary, co_head, acting];

    let active_on = |date: Date| -> Vec<HeadRole> {
        let mut roles: Vec<HeadRole> = all
            .iter()
            .filter(|(_, from, to, sup)| is_active_on(*from, *to, *sup, date))
            .map(|(role, _, _, _)| *role)
            .collect();
        roles.sort_by_key(|r| r.priority());
        roles
    };

    assert_eq!(active_on(d(2026, 1, 15)), vec![HeadRole::Primary]);
    assert_eq!(
        active_on(d(2026, 2, 15)),
        vec![HeadRole::Primary, HeadRole::CoHead]
    );
    assert_eq!(
        active_on(d(2026, 3, 10)),
        vec![HeadRole::Primary, HeadRole::CoHead, HeadRole::Acting]
    );
    assert_eq!(
        active_on(d(2026, 4, 1)),
        vec![HeadRole::Primary, HeadRole::CoHead]
    );
    assert_eq!(active_on(d(2026, 9, 1)), vec![HeadRole::Primary]);
}

#[test]
fn validate_end_date_rejects_date_before_start() {
    assert!(validate_end_date(d(2026, 4, 1), d(2026, 4, 1)).is_ok());
    let err = validate_end_date(d(2026, 4, 2), d(2026, 4, 1)).unwrap_err();
    assert_eq!(err.fields[0].code, "valid_to_before_valid_from");
}

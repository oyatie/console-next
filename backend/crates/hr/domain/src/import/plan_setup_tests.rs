// SPDX-License-Identifier: LicenseRef-Proprietary
//! Before go-live a value the file leaves out or nobody mapped is flagged for backfill and
//! the person comes in; after go-live it is asked first. Names and values are made up.

use time::macros::date;

use super::{World, row};
use crate::import::company_review::append_company_review;
use crate::import::plan::{Decisions, ImportRow};
use crate::import::review::{ReviewQueue, review_queue};

fn on_leave(key: &str, start: Option<&str>, kind: Option<&str>) -> ImportRow {
    let mut r = row(key, Some(&format!("N-{key}")), "Synthetic");
    r.status = Some("ON_LEAVE".into());
    r.leave_start_date = start.map(Into::into);
    r.leave_type = kind.map(Into::into);
    r
}

fn setup_world() -> World {
    let mut world = World::new(vec![]);
    world.setup = true;
    world
}

#[test]
fn in_setup_a_leave_without_its_start_or_type_comes_in_on_leave_flagged_for_backfill() {
    let rows = [
        on_leave("a", None, Some("ILLNESS")),
        on_leave("b", Some("2026-03-02"), None),
    ];
    let plan = setup_world().plan(&rows, &Decisions::default());
    let first = plan[0].new_person.as_ref().unwrap();
    assert_eq!((plan[0].outcome, first.status), ("insert", "ON_LEAVE"));
    let leave = first.leave.as_ref().unwrap();
    // The day it is recorded stands in until someone fills in the real start.
    assert_eq!(
        (leave.start_date.as_str(), leave.leave_type),
        (date!(2026 - 10 - 05).to_string().as_str(), "ILLNESS")
    );
    assert_eq!(first.data_health_flags, ["leave_start_missing"]);
    let second = plan[1].new_person.as_ref().unwrap();
    assert_eq!(second.leave.as_ref().unwrap().leave_type, "OTHER");
    assert_eq!(second.data_health_flags, ["leave_type_missing"]);
    let queue = review_queue(&rows, &plan, &[], &|_, _| None);
    let flagged: Vec<_> = (queue.items.iter())
        .map(|i| (i.reason, i.blocking, i.field))
        .collect();
    assert_eq!(
        flagged,
        [
            ("leave_start_missing", false, Some("leave_start_date")),
            ("leave_type_missing", false, Some("leave_type")),
        ]
    );
    // After go-live both are still asked first.
    let live = World::new(vec![]).plan(&rows, &Decisions::default());
    let codes: Vec<_> = live.iter().map(|p| p.refusal_code).collect();
    assert_eq!(
        codes,
        [Some("leave_start_required"), Some("leave_type_unmapped")]
    );
}

#[test]
fn in_setup_an_unknown_employment_type_comes_in_blank_and_flagged() {
    let mut r = row("a", Some("N-a"), "Synthetic");
    r.employment_type = Some("Special Contract".into());
    let plan = &setup_world().plan(std::slice::from_ref(&r), &Decisions::default())[0];
    let person = plan.new_person.as_ref().unwrap();
    assert_eq!(
        (plan.outcome, person.employment_type.as_deref()),
        ("insert", None)
    );
    assert_eq!(person.data_health_flags, ["employment_type_unmapped"]);
    // Still listed to answer, like after go-live.
    assert_eq!(plan.deferred.len(), 1);
    let live = &World::new(vec![]).plan(&[r], &Decisions::default())[0];
    assert!(
        live.new_person
            .as_ref()
            .unwrap()
            .data_health_flags
            .is_empty()
    );
}

#[test]
fn a_legal_entity_name_is_asked_once_for_every_row_that_names_it() {
    let named = |key: &str, company: &str| {
        let mut r = row(key, Some(&format!("N-{key}")), "Synthetic");
        r.company = company.into();
        r
    };
    let rows = [
        named("a", "Synthetic One Co"),
        named("b", "Synthetic One Co"),
        named("c", "Synthetic Two Co"),
        named("d", "Synthetic One Co"),
    ];
    let plan = World::new(vec![]).plan(&rows, &Decisions::default());
    let mut queue = ReviewQueue::default();
    append_company_review(&mut queue, &rows, &plan, &Decisions::default(), &|_, _| {
        None
    });
    let asked: Vec<_> = (queue.items.iter())
        .map(|i| (i.value.as_deref().unwrap(), i.rows, i.row))
        .collect();
    assert_eq!(
        asked,
        [
            ("Synthetic One Co", 3, Some(2)),
            ("Synthetic Two Co", 1, Some(2))
        ]
    );
    assert_eq!(queue.count, 2);
}

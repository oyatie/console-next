// SPDX-License-Identifier: LicenseRef-Proprietary
//! An updated sheet for people already on file: what it writes, what it hands to the order or
//! correction that owns it, and whom it asks about. Names and values are made up.

use time::macros::date;

use super::{World, person, row};
use crate::import::plan::{Decisions, IdentityPick, LeaveOnFile, OnFile, PlannedRow};

fn planned(world: &World, r: crate::import::plan::ImportRow) -> PlannedRow {
    world.plan(&[r], &Decisions::default()).remove(0)
}

/// `(field, route)` of what a row holds back.
fn held(plan: &PlannedRow) -> Vec<(&str, &str)> {
    plan.deferred.iter().map(|d| (d.field, d.route)).collect()
}

fn written(plan: &PlannedRow) -> Vec<(&str, Option<&str>, &str)> {
    (plan.facts.iter())
        .map(|f| (f.field.as_str(), f.from.as_deref(), f.to.as_str()))
        .collect()
}

fn employed() -> OnFile {
    let mut on_file = person("E-1", "Kim One", "ACTIVE");
    on_file.employment_type = Some("CONTRACT".into());
    on_file.has_profile = true;
    on_file
}

#[test]
fn a_title_and_a_work_site_wait_for_an_order_once_live() {
    let mut on_file = employed();
    on_file.worksite_name = Some("Site A".into());
    on_file.worksite_address = Some("1 Old Road".into());
    let mut changed = row("f|r2", Some("E-1"), "Kim One");
    changed.job = Some("Audit".into());
    changed.position = Some("Lead".into());
    changed.worksite_name = Some("Site B".into());
    changed.worksite_address = Some("2 New Road".into());
    let mut world = World::new(vec![on_file]);
    let live = planned(&world, changed.clone());
    let diff: Vec<_> = live.diff.iter().map(|d| d.field).collect();
    assert_eq!(diff, ["job"], "the job is a plain correction");
    assert_eq!(
        held(&live),
        [
            ("position", "lifecycle_transfer"),
            ("worksite_name", "lifecycle_transfer"),
            ("worksite_address", "lifecycle_transfer"),
        ]
    );
    // Before go-live the sheet is the source: every one is written.
    world.setup = true;
    let setup = planned(&world, changed);
    assert_eq!((setup.diff.len(), held(&setup).len()), (4, 0));
}

#[test]
fn another_workplace_is_named_for_an_order_and_the_same_one_is_no_change() {
    let (here, there) = (uuid::Uuid::new_v4(), uuid::Uuid::new_v4());
    let mut on_file = employed();
    on_file.workplace_id = Some(here);
    let mut world = World::new(vec![on_file]);
    (world.workplaces).extend([
        ("Plant 1".into(), vec![here]),
        ("Plant 2".into(), vec![there]),
    ]);
    let mut moved = row("f|r2", Some("E-1"), "Kim One");
    moved.workplace = Some("Plant 2".into());
    let plan = planned(&world, moved.clone());
    assert_eq!(held(&plan), [("workplace", "lifecycle_transfer")]);
    assert_eq!(
        (
            plan.deferred[0].from.as_deref(),
            plan.deferred[0].to.as_deref()
        ),
        (Some("Plant 1"), Some("Plant 2"))
    );
    moved.workplace = Some("Plant 1".into());
    assert_eq!(held(&planned(&world, moved)), []);
}

#[test]
fn an_unknown_number_asks_when_the_name_and_birth_date_are_on_file() {
    let mut on_file = employed();
    on_file.birth_date = Some(date!(1990 - 01 - 02));
    let world = World::new(vec![on_file]);
    let mut same = row("f|r2", Some("E-99"), "Kim One");
    same.birth_date = Some("1990-01-02".into());
    let asked = planned(&world, same.clone());
    assert_eq!(asked.outcome, "unresolved_identity");
    assert_eq!(
        (asked.candidates[0].employee_id, asked.candidates[0].basis),
        (world.people[0].id, "name_birth_date")
    );
    // Both answers finish the row: a new person keeps the number the sheet gives.
    let mut answers = Decisions::default();
    (answers.identity).insert("f|r2".into(), IdentityPick { employee_id: None });
    let new = &world.plan(std::slice::from_ref(&same), &answers)[0];
    assert_eq!(
        (new.outcome, new.employee_number.as_deref()),
        ("insert", Some("E-99"))
    );
    // A name alone, or a birth date that differs, is a new person as before.
    let mut undated = same.clone();
    undated.birth_date = None;
    assert_eq!(planned(&world, undated).outcome, "insert");
    let mut namesake = same;
    namesake.birth_date = Some("1991-01-02".into());
    assert_eq!(planned(&world, namesake).outcome, "insert");
}

#[test]
fn a_registration_number_that_differs_settles_a_namesake_of_one_birth_date() {
    let mut on_file = employed();
    on_file.birth_date = Some(date!(1990 - 01 - 02));
    on_file.rrn_hmac_v2 = Some(b"rrn:other".to_vec());
    let world = World::new(vec![on_file]);
    let mut same = row("f|r2", Some("E-99"), "Kim One");
    same.birth_date = Some("1990-01-02".into());
    assert_eq!(planned(&world, same).outcome, "insert");
}

#[test]
fn contract_and_probation_ends_are_recorded_first_and_held_once_recorded() {
    let mut changed = row("f|r2", Some("E-1"), "Kim One");
    changed.contract_end_date = Some("2027-03-03".into());
    changed.probation_end_date = Some("2024.06.03".into());
    let mut on_file = employed();
    // Nothing recorded: the first value is written, live or not.
    let first = planned(&World::new(vec![on_file.clone()]), changed.clone());
    let both = [
        ("contract_end_date", None, "2027-03-03"),
        ("probation_end_date", None, "2024-06-03"),
    ];
    assert_eq!((first.outcome, written(&first)), ("update", both.to_vec()));
    on_file.contract_end_date = Some("2026-03-03".into());
    on_file.probation_end_date = Some("2024-05-03".into());
    let mut world = World::new(vec![on_file]);
    let live = planned(&world, changed.clone());
    assert!(live.facts.is_empty());
    assert_eq!(
        held(&live),
        [
            ("contract_end_date", "lifecycle"),
            ("probation_end_date", "correction"),
        ]
    );
    assert_eq!(live.deferred[0].from.as_deref(), Some("2026-03-03"));
    world.setup = true;
    let setup = planned(&world, changed.clone());
    assert_eq!((written(&setup).len(), held(&setup).len()), (2, 0));
    // A probation confirmed as ended is no longer a date to change.
    world.people[0].probation_confirmed = true;
    assert_eq!(
        held(&planned(&world, changed.clone())),
        [("probation_end_date", "correction")]
    );
    // An equal date is no change, and a date before the hire date is refused.
    world.people[0].probation_confirmed = false;
    changed.probation_end_date = Some("2024-05-03".into());
    assert_eq!(written(&planned(&world, changed.clone())).len(), 1);
    changed.contract_end_date = Some("2024-01-01".into());
    let refused = planned(&world, changed);
    assert_eq!(
        (refused.refusal_code, refused.refusal_field),
        (Some("invalid_date"), Some("contract_end_date"))
    );
}

/// The profile holds both dates: without one, and with no employment type in the row to make
/// one, they wait instead of vanishing.
#[test]
fn an_end_date_with_no_employment_type_is_held() {
    let world = World::new(vec![person("E-1", "Kim One", "ACTIVE")]);
    let mut changed = row("f|r2", Some("E-1"), "Kim One");
    changed.contract_end_date = Some("2027-03-03".into());
    let alone = planned(&world, changed.clone());
    assert_eq!(held(&alone), [("contract_end_date", "correction")]);
    changed.employment_type = Some("CONTRACT".into());
    let typed = planned(&world, changed);
    assert_eq!(written(&typed), [("contract_end_date", None, "2027-03-03")]);
}

#[test]
fn leave_dates_that_differ_are_named_for_a_leave_order() {
    let mut on_file = employed();
    on_file.status = "ON_LEAVE".into();
    on_file.leave = Some(LeaveOnFile {
        start_date: "2026-05-01".into(),
        leave_type: Some("CHILDCARE".into()),
        expected_return_date: Some("2026-11-01".into()),
    });
    let mut world = World::new(vec![on_file]);
    let mut changed = row("f|r2", Some("E-1"), "Kim One");
    changed.leave_start_date = Some("2026-05-01".into());
    changed.leave_type = Some("CHILDCARE".into());
    changed.leave_return_date = Some("2027-01-31".into());
    for setup in [false, true] {
        world.setup = setup;
        let plan = planned(&world, changed.clone());
        assert_eq!(held(&plan), [("leave_return_date", "leave")]);
        assert_eq!(
            (
                plan.deferred[0].from.as_deref(),
                plan.deferred[0].to.as_deref()
            ),
            (Some("2026-11-01"), Some("2027-01-31"))
        );
    }
    changed.leave_return_date = Some("someday".into());
    assert_eq!(
        planned(&world, changed).refusal_field,
        Some("leave_return_date")
    );
}

#[test]
fn a_mobile_number_is_handed_on_to_be_weighed() {
    let world = World::new(vec![employed()]);
    let mut changed = row("f|r2", Some("E-1"), "Kim One");
    changed.has_phone = true;
    let plan = planned(&world, changed);
    assert_eq!(
        (plan.outcome, plan.staged_facts.as_slice()),
        ("update", &["phone".to_owned()][..])
    );
}

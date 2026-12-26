// SPDX-License-Identifier: LicenseRef-Proprietary
//! An updated sheet for people already on file: what it writes, what it hands to the order or
//! correction that owns it, and whom it asks about. Names and values are made up.

use time::macros::date;

use super::{World, person, row};
use crate::import::plan::{Decisions, IdentityPick, OnFile, PlannedRow};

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

/// The worksite's name and address are one place: a new name never stands beside the address of
/// the old one, nor a new address beside the old name.
#[test]
fn a_work_site_keeps_its_name_and_address_together() {
    let wrote = |plan: &PlannedRow| plan.diff.iter().map(|d| d.field).collect::<Vec<_>>();
    let site = |name: Option<&str>, address: Option<&str>| {
        let mut r = row("f|r2", Some("E-1"), "Kim One");
        (r.worksite_name, r.worksite_address) = (name.map(Into::into), address.map(Into::into));
        r
    };
    let mut on_file = employed();
    on_file.worksite_name = Some("Site A".into());
    let mut world = World::new(vec![on_file]);
    // The recorded place has no address: another place's is held with its name, its own is written.
    let ordered = "lifecycle_transfer";
    let moved = planned(&world, site(Some("Site B"), Some("2 New Road")));
    let both = [("worksite_name", ordered), ("worksite_address", ordered)];
    assert_eq!((wrote(&moved), held(&moved)), (vec![], both.to_vec()));
    let completed = planned(&world, site(Some("Site A"), Some("1 Old Road")));
    assert_eq!(wrote(&completed), ["worksite_address"]);
    // Before go-live a sheet that names another place and no address leaves the recorded one.
    world.setup = true;
    world.people[0].worksite_address = Some("1 Old Road".into());
    let named = planned(&world, site(Some("Site B"), None));
    assert_eq!((wrote(&named), held(&named)), (vec![], both[..1].to_vec()));
    let whole = planned(&world, site(Some("Site B"), Some("2 New Road")));
    assert_eq!((wrote(&whole).len(), held(&whole).len()), (2, 0));
}

/// A contract end before the recorded start is held for correction, with its own reason and that
/// start; one that waits for a renewal anyway is only named.
#[test]
fn a_contract_end_before_the_recorded_start_holds_its_row() {
    let mut changed = row("f|r2", Some("E-1"), "Kim One");
    changed.contract_end_date = Some("2025-06-01".into());
    let mut on_file = employed();
    on_file.contract_start_date = Some("2026-01-01".into());
    let mut world = World::new(vec![on_file]);
    let refused = Some(("end_before_contract_start", "contract_end_date"));
    let why = |plan: &PlannedRow| plan.refusal_code.zip(plan.refusal_field);
    let held_row = planned(&world, changed.clone());
    assert_eq!(why(&held_row), refused);
    assert_eq!(held_row.refusal_recorded.as_deref(), Some("2026-01-01"));
    world.people[0].contract_end_date = Some("2027-01-01".into());
    assert_eq!(
        held(&planned(&world, changed.clone())),
        [("contract_end_date", "lifecycle")]
    );
    world.setup = true;
    assert_eq!(why(&planned(&world, changed.clone())), refused);
    changed.contract_end_date = Some("2026-01-01".into());
    assert_eq!(written(&planned(&world, changed)).len(), 1);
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

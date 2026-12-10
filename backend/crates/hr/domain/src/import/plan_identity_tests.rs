// SPDX-License-Identifier: LicenseRef-Proprietary
//! Identity: a person is a name and a registration number. Matching by employee number, alias or
//! registration number; a mismatch is the operator's; a re-import of the same file asks nothing.

use super::{World, person, row};
use crate::import::plan::{Decisions, IdentityPick};

fn hashed(n: u8) -> Option<Vec<u8>> {
    Some(vec![n; 32])
}

#[test]
fn an_alias_or_a_registration_number_alone_finds_the_person() {
    let mut renumbered = person("S-1", "Kim Il", "ACTIVE");
    renumbered.aliases = vec!["E-1".into()];
    let mut sealed = person("E-2", "Lee Yi", "ACTIVE");
    sealed.rrn_hmac = hashed(2);
    let world = World::new(vec![renumbered, sealed]);
    let by_alias = row("a", Some("E-1"), "Kim Il");
    let mut by_rrn = row("b", None, "Lee Yi");
    by_rrn.rrn_hmac = hashed(2);
    let mut new_number = row("c", Some("X-9"), "Lee Yi");
    new_number.rrn_hmac = hashed(2);
    let plan = world.plan(&[by_alias, by_rrn], &Decisions::default());
    assert_eq!(
        (plan[0].matched_by, plan[0].employee_id),
        (Some("alias"), Some(world.people[0].id))
    );
    assert_eq!(
        (plan[1].outcome, plan[1].matched_by, plan[1].employee_id),
        ("unchanged", Some("rrn"), Some(world.people[1].id))
    );
    // A different employee number on the same person is named, never written.
    let plan = &world.plan(&[new_number], &Decisions::default())[0];
    assert_eq!(
        (plan.outcome, plan.employee_id),
        ("unchanged", Some(world.people[1].id))
    );
    assert_eq!(
        plan.deferred
            .iter()
            .map(|d| (d.field, d.route))
            .collect::<Vec<_>>(),
        [("employee_number", "employee_number_change")]
    );
}

#[test]
fn a_registration_number_under_another_name_is_a_mismatch_for_the_operator() {
    let mut sealed = person("E-2", "Lee Yi", "ACTIVE");
    sealed.rrn_hmac = hashed(2);
    let mut other = person("E-3", "Park Sam", "ACTIVE");
    other.rrn_hmac = hashed(3);
    let world = World::new(vec![sealed, other]);
    // A typo in the name (one file), and two rows whose numbers were swapped (another file): a
    // file never holds one number twice, the sealer refuses that as a duplicate.
    let mut renamed = row("a", None, "Lee Yisam");
    renamed.rrn_hmac = hashed(2);
    let mut swapped = row("b", None, "Park Sam");
    swapped.rrn_hmac = hashed(2);
    let mut swapped_back = row("c", None, "Lee Yi");
    swapped_back.rrn_hmac = hashed(3);
    let mut plan = world.plan(&[renamed], &Decisions::default());
    plan.extend(world.plan(&[swapped, swapped_back], &Decisions::default()));
    for (planned, person) in plan.iter().zip([0, 0, 1]) {
        assert_eq!(
            (planned.outcome, planned.refusal_code, planned.refusal_field),
            ("refused", Some("identity_mismatch"), Some("name"))
        );
        assert_eq!(
            planned
                .candidates
                .iter()
                .map(|c| (c.employee_id, c.basis))
                .collect::<Vec<_>>(),
            [(world.people[person].id, "rrn")]
        );
    }
}

#[test]
fn a_new_person_is_a_name_and_a_registration_number() {
    let world = World::new(vec![person("E-1", "Kim Il", "ACTIVE")]);
    let mut bare = row("a", None, "Park Sae");
    bare.rrn_hmac_v2 = None;
    // An employee number on file is still that person, with or without the number.
    let mut known = row("b", Some("E-1"), "Kim Il");
    known.rrn_hmac_v2 = None;
    // A declared pending hire with no number issued yet is the one exception.
    let mut pending = row("c", Some("E-7"), "Choi Chil");
    pending.rrn_hmac_v2 = None;
    pending.id_type = Some("NOT_ISSUED".into());
    pending.status = Some("PRE_HIRE".into());
    pending.hire_date = Some("2026-11-02".into());
    let plan = world.plan(&[bare, known, pending], &Decisions::default());
    assert_eq!(
        (plan[0].outcome, plan[0].refusal_code, plan[0].refusal_field),
        ("refused", Some("identity_number_required"), Some("rrn"))
    );
    assert_eq!(
        (plan[1].outcome, plan[1].employee_id),
        ("unchanged", Some(world.people[0].id))
    );
    assert_eq!(plan[2].outcome, "insert");
}

#[test]
fn one_registration_number_on_two_rows_of_a_file_is_refused_on_both() {
    let world = World::new(vec![]);
    let mut first = row("a", Some("E-1"), "Kim Il");
    first.rrn_hmac_v2 = hashed(7);
    let mut second = row("b", Some("E-2"), "Kim Yi");
    second.rrn_hmac_v2 = hashed(7);
    let plan = world.plan(
        &[first, second, row("c", Some("E-3"), "Kim Sam")],
        &Decisions::default(),
    );
    for planned in &plan[..2] {
        assert_eq!(
            (planned.refusal_code, planned.refusal_field),
            (Some("duplicate_in_file"), Some("rrn"))
        );
    }
    assert_eq!(plan[2].outcome, "insert");
}

#[test]
fn a_namesake_whose_stored_number_differs_is_someone_else() {
    let mut first = person("E-1", "Hong Gildong", "ACTIVE");
    first.rrn_hmac_v2 = hashed(1);
    let mut second = person("E-2", "Hong Gildong", "ACTIVE");
    second.rrn_hmac_v2 = hashed(2);
    let world = World::new(vec![first, second.clone()]);
    let mut third = row("x", None, "Hong Gildong");
    third.rrn_hmac_v2 = hashed(3);
    let plan = &world.plan(std::slice::from_ref(&third), &Decisions::default())[0];
    assert_eq!((plan.outcome, plan.candidates.len()), ("insert", 0));
    // A namesake with no stored number may still be them: the operator decides.
    let mut unsealed = person("E-3", "Hong Gildong", "ACTIVE");
    unsealed.rrn_hmac_v2 = None;
    let world = World::new(vec![second, unsealed]);
    let plan = &world.plan(&[third], &Decisions::default())[0];
    assert_eq!(plan.outcome, "unresolved_identity");
    assert_eq!(
        plan.candidates
            .iter()
            .map(|c| c.employee_id)
            .collect::<Vec<_>>(),
        [world.people[1].id]
    );
}

#[test]
fn the_same_file_imported_twice_updates_and_asks_nothing() {
    let rows: Vec<_> = [
        ("a", "Kim Il"),
        ("b", "Hong Gildong"),
        ("c", "Hong Gildong"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (key, name))| {
        let mut r = row(key, None, name);
        r.rrn_hmac_v2 = hashed(10 + i as u8);
        r.job = Some("HR".into());
        r
    })
    .collect();
    let first = World::new(vec![]).plan(&rows, &Decisions::default());
    assert!(first.iter().all(|p| p.outcome == "insert"));
    // What the first apply created, as the second dry run finds it.
    let people: Vec<_> = rows
        .iter()
        .map(|r| {
            let mut p = person("", &r.name, "ACTIVE");
            p.employee_number = None;
            p.rrn_hmac_v2 = r.rrn_hmac_v2.clone();
            p.job = r.job.clone();
            p
        })
        .collect();
    let world = World::new(people);
    let second = world.plan(&rows, &Decisions::default());
    for (planned, person) in second.iter().zip(&world.people) {
        assert_eq!(
            (
                planned.outcome,
                planned.employee_id,
                planned.candidates.len()
            ),
            ("unchanged", Some(person.id), 0)
        );
    }
    // An edited file updates the same people.
    let mut edited = rows.clone();
    edited[1].job = Some("Admin".into());
    let third = world.plan(&edited, &Decisions::default());
    assert_eq!(
        (third[1].outcome, third[1].employee_id),
        ("update", Some(world.people[1].id))
    );
    assert!(third.iter().all(|p| p.outcome != "insert"));
}

#[test]
fn a_hire_date_for_someone_on_file_without_one_is_a_correction_not_a_write() {
    let mut undated = person("E-1", "Kim Il", "ACTIVE");
    undated.period_starts = Vec::new();
    let world = World::new(vec![undated]);
    let plan = &world.plan(&[row("a", Some("E-1"), "Kim Il")], &Decisions::default())[0];
    assert_eq!(plan.outcome, "unchanged");
    assert_eq!(
        plan.deferred
            .iter()
            .map(|d| (d.field, d.to.as_deref(), d.route))
            .collect::<Vec<_>>(),
        [("hire_date", Some("2024-03-04"), "correction")]
    );
}

#[test]
fn a_pick_never_overrides_a_registration_number_on_file() {
    let mut sealed = person("E-2", "Lee Yi", "ACTIVE");
    sealed.rrn_hmac = hashed(2);
    let world = World::new(vec![sealed, person("E-3", "Park Sam", "ACTIVE")]);
    let mut numbered = row("a", None, "Lee Yi");
    numbered.rrn_hmac = hashed(2);
    let picked = |employee_id| {
        let mut decisions = Decisions::default();
        decisions
            .identity
            .insert("a".into(), IdentityPick { employee_id });
        world
            .plan(std::slice::from_ref(&numbered), &decisions)
            .remove(0)
    };
    // Picked as new, or as someone else, after typing a number that belongs to a person on file.
    for planned in [picked(None), picked(Some(world.people[1].id))] {
        assert_eq!(
            (planned.outcome, planned.refusal_code, planned.refusal_field),
            ("refused", Some("identity_conflict"), Some("rrn"))
        );
        assert_eq!(
            planned
                .candidates
                .iter()
                .map(|c| c.employee_id)
                .collect::<Vec<_>>(),
            [world.people[0].id]
        );
    }
    // Picking the person the number names stands.
    let same = picked(Some(world.people[0].id));
    assert_eq!(same.employee_id, Some(world.people[0].id));
}

#[test]
fn a_later_hire_date_on_someone_who_left_is_a_rehire_not_a_mismatch() {
    let mut left = person("E-1", "Kim Il", "EXITED");
    left.exit_date = Some(time::macros::date!(2024 - 12 - 31));
    let world = World::new(vec![left]);
    let mut back = row("a", Some("E-1"), "Kim Il");
    back.hire_date = Some("2025-06-01".into());
    let planned = world
        .plan(std::slice::from_ref(&back), &Decisions::default())
        .remove(0);
    assert_eq!(planned.refusal_code, None, "{planned:?}");
    assert!(
        planned
            .deferred
            .iter()
            .any(|d| (d.field, d.route, d.to.as_deref())
                == ("employment_status", "rehire", Some("2025-06-01"))),
        "{:?}",
        planned.deferred
    );
    // A date inside the time they worked is still a mismatch for the operator.
    back.hire_date = Some("2024-06-01".into());
    let planned = world.plan(&[back], &Decisions::default()).remove(0);
    assert_eq!(
        (planned.refusal_code, planned.refusal_field),
        (Some("identity_mismatch"), Some("hire_date"))
    );
}

#[test]
fn a_pick_among_the_people_a_number_names_settles_the_row() {
    // Two people on file share the number: the row waits, and picking either one is that person.
    let mut first = person("E-2", "Lee Yi", "ACTIVE");
    first.rrn_hmac = hashed(2);
    let mut second = person("E-3", "Lee Yi", "EXITED");
    second.rrn_hmac = hashed(2);
    let world = World::new(vec![first, second]);
    let mut numbered = row("a", None, "Lee Yi");
    numbered.rrn_hmac = hashed(2);
    let waiting = world
        .plan(std::slice::from_ref(&numbered), &Decisions::default())
        .remove(0);
    assert_eq!(waiting.outcome, "unresolved_identity");
    for picked in [world.people[0].id, world.people[1].id] {
        let mut decisions = Decisions::default();
        decisions.identity.insert(
            "a".into(),
            IdentityPick {
                employee_id: Some(picked),
            },
        );
        let planned = world
            .plan(std::slice::from_ref(&numbered), &decisions)
            .remove(0);
        assert_eq!(
            (planned.refusal_code, planned.employee_id),
            (None, Some(picked)),
            "{planned:?}"
        );
    }
}

/// The word the Korean form's list writes for `code` in the `key` column.
fn korean_word(key: &str, code: &str) -> String {
    use crate::import::form::{form_columns, form_spec};
    let spec = form_spec().columns.iter().find(|c| c.key == key).unwrap();
    let at = spec
        .options
        .iter()
        .flat_map(|o| &o.values)
        .position(|o| o.code == code)
        .unwrap();
    form_columns(true)
        .into_iter()
        .find(|c| c.key == key)
        .unwrap()
        .options[at]
        .value
        .clone()
}

#[test]
fn every_word_the_korean_form_writes_plans_as_its_code() {
    use crate::import::form::form_spec;
    let world = World::new(vec![]);
    let plan_with = |key: &str, text: &str| {
        let mut r = row("a", None, "Kim Il");
        match key {
            // A pending hire whose number is not issued: no number, a birth date, no hire date.
            "id_type" => {
                r.rrn_hmac_v2 = None;
                r.hire_date = None;
                r.status = Some("PRE_HIRE".into());
                r.birth_date = Some("1994-01-01".into());
            }
            "leave_type" => {
                r.status = Some("ON_LEAVE".into());
                r.leave_start_date = Some("2025-01-02".into());
                r.leave_return_date = Some("2025-12-31".into());
            }
            _ => {}
        }
        let slot = match key {
            "id_type" => &mut r.id_type,
            "employment_status" => &mut r.status,
            "employment_type" => &mut r.employment_type,
            "leave_type" => &mut r.leave_type,
            other => panic!("no slot for {other}"),
        };
        *slot = Some(text.to_owned());
        world.plan(&[r], &Decisions::default()).remove(0)
    };
    let mut planned = 0;
    for column in form_spec().columns.iter().filter(|c| c.options.is_some()) {
        for option in column.options.iter().flat_map(|o| &o.values) {
            let word = korean_word(&column.key, &option.code);
            assert_eq!(
                plan_with(&column.key, &word),
                plan_with(&column.key, &option.code),
                "{word}"
            );
            planned += 1;
        }
    }
    assert!(planned > 20);
    // The codes plan as meant: the pending hire comes in without a number, the leave is typed.
    let pending = plan_with("id_type", &korean_word("id_type", "NOT_ISSUED"));
    assert_eq!(
        (
            pending.outcome,
            pending
                .new_person
                .as_ref()
                .and_then(|p| p.id_type.as_deref())
        ),
        ("insert", Some("NOT_ISSUED")),
        "{pending:?}"
    );
    let injury = plan_with("leave_type", &korean_word("leave_type", "WORK_INJURY"));
    assert_eq!(
        injury
            .new_person
            .as_ref()
            .and_then(|p| p.leave.as_ref())
            .map(|l| l.leave_type),
        Some("WORK_INJURY"),
        "{injury:?}"
    );
}

//! IMPORT-2: matching order, namesakes, setup status facts and employee number
//! numbering.

use std::collections::{BTreeMap, BTreeSet};

use time::macros::date;
use uuid::Uuid;

use super::{World, person, row};
use crate::import::numbering::{NumberRule, Numbering};
use crate::import::plan::{Decisions, IdentityPick};

fn hashed(n: u8) -> Option<Vec<u8>> {
    Some(vec![n; 32])
}

#[test]
fn an_alias_or_a_registration_number_alone_finds_the_person() {
    let mut renumbered = person("S-1", "김일", "ACTIVE");
    renumbered.aliases = vec!["E-1".into()];
    let mut sealed = person("E-2", "이이", "ACTIVE");
    sealed.rrn_hmac = hashed(2);
    let world = World::new(vec![renumbered, sealed]);
    let by_alias = row("a", Some("E-1"), "김일");
    let mut by_rrn = row("b", None, "이이");
    by_rrn.rrn_hmac = hashed(2);
    let mut new_number = row("c", Some("X-9"), "이이");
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
    let mut sealed = person("E-2", "이이", "ACTIVE");
    sealed.rrn_hmac = hashed(2);
    let mut other = person("E-3", "박삼", "ACTIVE");
    other.rrn_hmac = hashed(3);
    let world = World::new(vec![sealed, other]);
    // A typo in the name, and two rows whose numbers were swapped.
    let mut renamed = row("a", None, "이이삼");
    renamed.rrn_hmac = hashed(2);
    let mut swapped = row("b", None, "박삼");
    swapped.rrn_hmac = hashed(2);
    let mut swapped_back = row("c", None, "이이");
    swapped_back.rrn_hmac = hashed(3);
    let plan = world.plan(&[renamed, swapped, swapped_back], &Decisions::default());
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
    let world = World::new(vec![person("E-1", "김일", "ACTIVE")]);
    let mut bare = row("a", None, "박새");
    bare.rrn_hmac_v2 = None;
    // An employee number on file is still that person, with or without the number.
    let mut known = row("b", Some("E-1"), "김일");
    known.rrn_hmac_v2 = None;
    // A declared pending hire with no number issued yet is the one exception.
    let mut pending = row("c", Some("E-7"), "최칠");
    pending.rrn_hmac_v2 = None;
    pending.id_type = Some("NOT_ISSUED".into());
    pending.status = Some("입사예정".into());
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
    let mut first = row("a", Some("E-1"), "김일");
    first.rrn_hmac_v2 = hashed(7);
    let mut second = row("b", Some("E-2"), "김이");
    second.rrn_hmac_v2 = hashed(7);
    let plan = world.plan(
        &[first, second, row("c", Some("E-3"), "김삼")],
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
    let mut first = person("E-1", "홍길동", "ACTIVE");
    first.rrn_hmac_v2 = hashed(1);
    let mut second = person("E-2", "홍길동", "ACTIVE");
    second.rrn_hmac_v2 = hashed(2);
    let world = World::new(vec![first, second.clone()]);
    let mut third = row("x", None, "홍길동");
    third.rrn_hmac_v2 = hashed(3);
    let plan = &world.plan(std::slice::from_ref(&third), &Decisions::default())[0];
    assert_eq!((plan.outcome, plan.candidates.len()), ("insert", 0));
    // A namesake with no stored number may still be them: the operator decides.
    let mut unsealed = person("E-3", "홍길동", "ACTIVE");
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
    let rows: Vec<_> = [("a", "김일"), ("b", "홍길동"), ("c", "홍길동")]
        .iter()
        .enumerate()
        .map(|(i, (key, name))| {
            let mut r = row(key, None, name);
            r.rrn_hmac_v2 = hashed(10 + i as u8);
            r.job = Some("인사".into());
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
    edited[1].job = Some("총무".into());
    let third = world.plan(&edited, &Decisions::default());
    assert_eq!(
        (third[1].outcome, third[1].employee_id),
        ("update", Some(world.people[1].id))
    );
    assert!(third.iter().all(|p| p.outcome != "insert"));
}

#[test]
fn a_hire_date_for_someone_on_file_without_one_is_a_correction_not_a_write() {
    let mut undated = person("E-1", "김일", "ACTIVE");
    undated.period_starts = Vec::new();
    let world = World::new(vec![undated]);
    let plan = &world.plan(&[row("a", Some("E-1"), "김일")], &Decisions::default())[0];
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
fn a_number_and_an_rrn_naming_two_people_is_a_conflict_not_a_merge() {
    let mut other = person("E-2", "김일", "ACTIVE");
    other.rrn_hmac = hashed(9);
    let mut first = person("E-1", "김일", "ACTIVE");
    first.rrn_hmac = hashed(1);
    let world = World::new(vec![first, other]);
    let mut both = row("a", Some("E-1"), "김일");
    both.rrn_hmac = hashed(9);
    let plan = &world.plan(&[both], &Decisions::default())[0];
    assert_eq!(
        (plan.refusal_code, plan.refusal_field),
        (Some("identity_conflict"), Some("rrn"))
    );
    assert_eq!(plan.candidates[0].employee_id, world.people[1].id);
    let mut mismatch = person("E-3", "박삼", "ACTIVE");
    mismatch.rrn_hmac = hashed(3);
    let world = World::new(vec![mismatch]);
    let mut differs = row("b", Some("E-3"), "박삼");
    differs.rrn_hmac = hashed(4);
    let plan = &world.plan(&[differs], &Decisions::default())[0];
    assert_eq!(
        (plan.refusal_code, plan.refusal_field),
        (Some("identity_mismatch"), Some("rrn"))
    );
}

#[test]
fn namesakes_are_told_apart_by_identity_details_never_by_a_suffix() {
    let mut a = person("E-1", "홍길동", "ACTIVE");
    a.birth_date = Some(date!(1990 - 01 - 15));
    let mut b = person("E-2", "홍길동", "ACTIVE");
    b.org_unit = Some("영업팀".into());
    let world = World::new(vec![a, b]);
    let plan = &world.plan(&[row("x", None, "홍길동")], &Decisions::default())[0];
    assert_eq!(plan.outcome, "unresolved_identity");
    assert_eq!(plan.name, "홍길동");
    let masked: Vec<_> = plan
        .candidates
        .iter()
        .map(|c| c.birth_date_masked.clone())
        .collect();
    assert_eq!(masked, [Some("1990-01-**".into()), None]);
    assert_eq!(plan.candidates[1].org_unit.as_deref(), Some("영업팀"));
    // Two records with one RRN (a rehire) are candidates too.
    let mut c = person("E-3", "김삼", "EXITED");
    c.rrn_hmac = hashed(5);
    let mut d = person("E-4", "김삼", "ACTIVE");
    d.rrn_hmac = hashed(5);
    let world = World::new(vec![c, d]);
    let mut twice = row("y", None, "김삼");
    twice.rrn_hmac = hashed(5);
    let plan = &world.plan(&[twice], &Decisions::default())[0];
    assert_eq!(plan.outcome, "unresolved_identity");
    assert!(plan.candidates.iter().all(|c| c.basis == "rrn"));
    // Choosing "new" while the employee number is someone's is refused.
    let decisions = Decisions {
        identity: BTreeMap::from([("z".into(), IdentityPick { employee_id: None })]),
        ..Decisions::default()
    };
    let plan = &world.plan(&[row("z", Some("E-3"), "김삼")], &decisions)[0];
    assert_eq!(plan.refusal_code, Some("identity_conflict"));
}

#[test]
fn a_stated_status_is_a_setup_fact_that_must_agree_with_the_dates() {
    let world = World::new(vec![]);
    let with = |key: &str, status: &str| {
        let mut r = row(key, Some(&format!("N-{key}")), "가나");
        r.status = Some(status.into());
        r
    };
    let mut leave = with("a", "휴직");
    leave.leave_start_date = Some("2026-03-02".into());
    leave.leave_type = Some("육아휴직".into());
    leave.leave_return_date = Some("2027-03-01".into());
    let mut no_start = with("b", "휴직");
    no_start.leave_type = Some("병가".into());
    let mut no_type = with("c", "휴직");
    no_type.leave_start_date = Some("2026-03-02".into());
    let gone = with("d", "퇴사");
    let mut active_but_left = with("e", "재직");
    active_but_left.exit_date = Some("2025-01-01".into());
    let odd = with("f", "파견");
    let plan = world.plan(
        &[leave, no_start, no_type, gone, active_but_left, odd.clone()],
        &Decisions::default(),
    );
    let new = plan[0].new_person.as_ref().unwrap();
    assert_eq!(new.status, "ON_LEAVE");
    let setup = new.leave.as_ref().unwrap();
    assert_eq!(
        (setup.start_date.as_str(), setup.leave_type),
        ("2026-03-02", "CHILDCARE")
    );
    assert_eq!(setup.expected_return_date.as_deref(), Some("2027-03-01"));
    let codes: Vec<_> = plan[1..].iter().map(|p| p.refusal_code.unwrap()).collect();
    assert_eq!(
        codes,
        [
            "leave_start_required",
            "leave_type_unmapped",
            "exit_date_required",
            "status_conflict",
            "status_unmapped"
        ]
    );
    let decisions = Decisions {
        status_map: BTreeMap::from([("파견".into(), "ACTIVE".into())]),
        ..Decisions::default()
    };
    assert_eq!(
        world.plan(&[odd], &decisions)[0]
            .new_person
            .as_ref()
            .unwrap()
            .status,
        "ACTIVE"
    );
}

#[test]
fn a_new_person_without_a_number_gets_the_rules_next_one_or_none() {
    let mut world = World::new(vec![]);
    let rows = [
        row("a", None, "가"),
        row("b", None, "나"),
        row("c", Some("E-000005"), "다"),
    ];
    let unnumbered = world.plan(&rows, &Decisions::default());
    assert_eq!(
        unnumbered[0].new_person.as_ref().unwrap().employee_number,
        None
    );
    world.numbering = Numbering {
        assign: true,
        taken: BTreeSet::from(["E-000004".into()]),
        ..Numbering::default()
    };
    let plan = world.plan(&rows, &Decisions::default());
    let numbers: Vec<_> = plan
        .iter()
        .map(|p| p.employee_number.clone().unwrap())
        .collect();
    assert_eq!(numbers, ["E-000006", "E-000007", "E-000005"]);
    assert_eq!(
        plan[0].new_person.as_ref().unwrap().employee_number_source,
        Some("rule")
    );
    let workplace = Uuid::new_v4();
    world.numbering.by_workplace.insert(
        workplace,
        NumberRule {
            prefix: "P".into(),
            width: 3,
        },
    );
    assert_eq!(world.numbering.rule_for(Some(workplace)).format(1), "P001");
    // The operator's own number, refused when someone holds it.
    let decisions = Decisions {
        employee_numbers: BTreeMap::from([
            ("a".into(), "M-1".into()),
            ("b".into(), "E-000004".into()),
        ]),
        ..Decisions::default()
    };
    let plan = world.plan(&rows[..2], &decisions);
    assert_eq!(
        plan[0].new_person.as_ref().unwrap().employee_number_source,
        Some("manual")
    );
    assert_eq!(plan[1].refusal_code, Some("employee_number_taken"));
    // A file number a voided record still holds is refused, not inserted.
    let plan = world.plan(&[row("d", Some("E-000004"), "라")], &Decisions::default());
    assert_eq!(plan[0].refusal_code, Some("employee_number_taken"));
}

use std::collections::BTreeMap;

use time::macros::date;
use uuid::Uuid;

use crate::import::plan::{Decisions, Exclusion, IdentityPick, ImportRow, OnFile};

pub(super) fn row(key: &str, number: Option<&str>, name: &str) -> ImportRow {
    ImportRow {
        source_key: key.into(),
        sheet: "명부".into(),
        row: 2,
        name: name.into(),
        name_key: crate::import::cells::name_key(name),
        company: "".into(),
        employee_number: number.map(Into::into),
        hire_date: Some("2024-03-04".into()),
        org_unit: Some("인사팀".into()),
        position: Some("사원".into()),
        // Every new person needs a registration number: a distinct one per row key.
        rrn_hmac_v2: Some(format!("rrn:{key}").into_bytes()),
        ..ImportRow::default()
    }
}

pub(super) fn person(number: &str, name: &str, status: &str) -> OnFile {
    OnFile {
        id: Uuid::new_v4(),
        employee_number: Some(number.into()),
        name: name.into(),
        name_key: crate::import::cells::name_key(name),
        status: status.into(),
        company: "Co".into(),
        period_starts: vec![date!(2024 - 03 - 04)],
        org_unit: Some("인사팀".into()),
        position: Some("사원".into()),
        observed: "2026-10-01T00:00:00Z".into(),
        ..OnFile::default()
    }
}

#[path = "plan_world_tests.rs"]
mod world;
pub(super) use world::World;

#[test]
fn a_known_number_is_that_person_whatever_its_place_in_the_file() {
    let world = World::new(vec![
        person("E-1", "김일", "ACTIVE"),
        person("E-2", "이이", "ACTIVE"),
    ]);
    // The same file re-uploaded with a row inserted above: positions moved.
    let rows = [
        row("f|r2", Some("E-9"), "박새"),
        row("f|r3", Some("E-1"), "김일"),
        row("f|r4", Some("E-2"), "이이"),
    ];
    let plan = world.plan(&rows, &Decisions::default());
    assert_eq!(plan[0].outcome, "insert");
    assert_eq!(plan[1].employee_id, Some(world.people[0].id));
    assert_eq!(plan[2].employee_id, Some(world.people[1].id));
    assert!(plan[1..].iter().all(|r| r.outcome == "unchanged"));
}

#[test]
fn import_never_moves_status_unit_or_exit_it_defers_them() {
    let mut on_leave = person("E-1", "김일", "ON_LEAVE");
    on_leave.job = Some("회계".into());
    let world = World::new(vec![on_leave]);
    let mut changed = row("f|r2", Some("E-1"), "김일");
    changed.job = Some("인사".into());
    changed.org_unit = Some("총무팀".into());
    changed.exit_date = Some("2026-09-30".into());
    let plan = &world.plan(&[changed], &Decisions::default())[0];
    assert_eq!(plan.outcome, "update");
    assert_eq!(plan.diff.len(), 1);
    assert_eq!(
        (plan.diff[0].field, plan.diff[0].to.as_str()),
        ("job", "인사")
    );
    let routes: Vec<_> = plan.deferred.iter().map(|d| (d.field, d.route)).collect();
    assert_eq!(
        routes,
        [
            ("org_unit", "lifecycle_transfer"),
            ("exit_date", "exit_case")
        ]
    );
}

#[test]
fn a_contradiction_is_identity_mismatch_not_a_rename() {
    let mut known = person("E-1", "김일", "ACTIVE");
    known.birth_date = Some(date!(1990 - 01 - 01));
    let world = World::new(vec![known]);
    let renamed = row("a", Some("E-1"), "김다른");
    let mut reborn = row("b", Some("E-1"), "김일");
    reborn.birth_date = Some("1991-01-01".into());
    let mut rehired = row("c", Some("E-1"), "김일");
    rehired.hire_date = Some("2025-01-01".into());
    let plan = world.plan(&[renamed], &Decisions::default());
    assert_eq!(
        (plan[0].refusal_code, plan[0].refusal_field),
        (Some("identity_mismatch"), Some("name"))
    );
    let plan = world.plan(&[reborn], &Decisions::default());
    assert_eq!(plan[0].refusal_field, Some("birth_date"));
    let plan = world.plan(&[rehired], &Decisions::default());
    assert_eq!(plan[0].refusal_field, Some("hire_date"));
}

#[test]
fn a_number_twice_in_the_file_is_refused_on_both_rows() {
    let world = World::new(vec![]);
    let plan = world.plan(
        &[row("a", Some("E-7"), "김일"), row("b", Some("E-7"), "김이")],
        &Decisions::default(),
    );
    assert!(
        plan.iter()
            .all(|r| r.refusal_code == Some("duplicate_in_file"))
    );
}

#[test]
fn a_row_without_a_number_waits_for_the_operator_when_a_namesake_exists() {
    let world = World::new(vec![person("E-1", "김일", "EXITED")]);
    let bare = row("a", None, "김 일");
    let plan = world.plan(std::slice::from_ref(&bare), &Decisions::default());
    assert_eq!(plan[0].outcome, "unresolved_identity");
    assert_eq!(plan[0].candidates[0].basis, "name_only");
    let mut decisions = Decisions::default();
    decisions
        .identity
        .insert("a".into(), IdentityPick { employee_id: None });
    assert_eq!(
        world.plan(std::slice::from_ref(&bare), &decisions)[0].outcome,
        "insert"
    );
    decisions.identity.insert(
        "a".into(),
        IdentityPick {
            employee_id: Some(world.people[0].id),
        },
    );
    let picked = &world.plan(&[bare], &decisions)[0];
    assert_eq!(picked.employee_id, Some(world.people[0].id));
    assert_eq!(picked.deferred[0].route, "rehire");
}

#[test]
fn a_new_person_without_a_hire_date_comes_in_flagged_and_still_bound_to_its_unit() {
    let mut world = World::new(vec![]);
    let unit = world.units["인사팀"][0];
    let workplace = Uuid::new_v4();
    world.unit_workplaces.insert(unit, workplace);
    let mut undated = row("a", Some("E-1"), "김일");
    undated.hire_date = None;
    let mut undated_pre_hire = row("p", Some("E-9"), "Kim Yejeong");
    undated_pre_hire.hire_date = None;
    undated_pre_hire.status = Some("PRE_HIRE".into());
    let mut garbled = row("b", Some("E-2"), "김이");
    garbled.hire_date = Some("내년 봄".into());
    let mut elsewhere = row("c", Some("E-3"), "김삼");
    elsewhere.org_unit = Some("없는팀".into());
    let plan = world.plan(
        &[undated, undated_pre_hire, garbled, elsewhere.clone()],
        &Decisions::default(),
    );
    assert_eq!(plan[0].outcome, "insert");
    let admitted = plan[0].new_person.as_ref().unwrap();
    assert_eq!(admitted.hire_date, None);
    assert_eq!(admitted.status, "ACTIVE");
    assert_eq!(admitted.data_health_flags, vec!["missing_hire_date"]);
    // Still bound to its department and placed at the department's workplace.
    assert_eq!(
        (admitted.org_unit_id, admitted.workplace_id),
        (Some(unit), Some(workplace))
    );
    assert_eq!(admitted.unplaced_reason, None);
    let pre_hire = plan[1].new_person.as_ref().unwrap();
    assert_eq!((plan[1].outcome, pre_hire.status), ("insert", "PRE_HIRE"));
    assert_eq!(pre_hire.data_health_flags, vec!["missing_hire_date"]);
    assert_eq!(
        (plan[2].refusal_code, plan[2].refusal_field),
        (Some("invalid_date"), Some("hire_date"))
    );
    // An unknown unit is no question that blocks apply: unplaced, name kept.
    let unplaced = plan[3].new_person.as_ref().unwrap();
    assert_eq!(
        (plan[3].outcome, plan[3].unit_name.as_deref()),
        ("insert", Some("없는팀"))
    );
    assert_eq!(
        (unplaced.org_unit_id, unplaced.org_unit.as_deref()),
        (None, None)
    );
    assert_eq!(unplaced.unresolved_org_unit.as_deref(), Some("없는팀"));
    let unit = Uuid::new_v4();
    let decisions = Decisions {
        unit_map: BTreeMap::from([("없는팀".into(), Some(unit))]),
        ..Decisions::default()
    };
    let mapped = &world.plan(&[elsewhere], &decisions)[0];
    assert_eq!(mapped.new_person.as_ref().unwrap().org_unit_id, Some(unit));
}

#[test]
fn future_and_former_people_get_their_status() {
    let mut world = World::new(vec![]);
    let mut future = row("a", Some("E-1"), "김일");
    future.hire_date = Some("2026-11-01".into());
    let mut former = row("b", Some("E-2"), "김이");
    former.exit_date = Some("2025-12-31".into());
    let plan = world.plan(&[future, former.clone()], &Decisions::default());
    assert_eq!(plan[0].new_person.as_ref().unwrap().status, "PRE_HIRE");
    let loaded = plan[1].new_person.as_ref().unwrap();
    assert_eq!((loaded.status, loaded.migrated_former), ("EXITED", true));
    world.former_load_open = false;
    let plan = world.plan(&[former], &Decisions::default());
    assert_eq!(plan[0].refusal_code, Some("former_load_closed"));
}

#[test]
fn a_former_employee_without_a_hire_date_is_refused_at_the_dry_run() {
    let world = World::new(vec![]);
    let mut undated_former = row("f", Some("E-8"), "Kim Jeon");
    undated_former.hire_date = None;
    undated_former.exit_date = Some("2025-12-31".into());
    let mut stated_former = undated_former.clone();
    stated_former.source_key = "g".into();
    // A second person has their own registration number; a shared one is a duplicate in the file.
    stated_former.rrn_hmac_v2 = Some(b"rrn:g".to_vec());
    stated_former.employee_number = Some("E-7".into());
    stated_former.status = Some("EXITED".into());
    for former in world.plan(&[undated_former, stated_former], &Decisions::default()) {
        assert_eq!(
            (former.refusal_code, former.refusal_field),
            (Some("hire_date_required"), Some("hire_date"))
        );
    }
}

#[test]
fn an_excluded_row_is_only_excluded() {
    let world = World::new(vec![]);
    let decisions = Decisions {
        exclusions: BTreeMap::from([(
            "a".into(),
            Exclusion {
                reason_code: "OUT_OF_SCOPE".into(),
                note: None,
            },
        )]),
        ..Decisions::default()
    };
    let mut broken = row("a", Some("E-1"), "김일");
    broken.hire_date = Some("??".into());
    let plan = &world.plan(&[broken], &decisions)[0];
    assert_eq!(
        (plan.outcome, plan.exclusion_code.as_deref()),
        ("excluded", Some("OUT_OF_SCOPE"))
    );
    assert!(plan.is_settled());
}

#[path = "plan_place_tests.rs"]
mod place;

#[path = "plan_file_place_tests.rs"]
mod file_place;

#[path = "plan_import2_tests.rs"]
mod import2;

#[path = "plan_identity_tests.rs"]
mod identity;

#[path = "plan_form_words_tests.rs"]
mod form_words;

#[path = "summary_tests.rs"]
mod summary;

#[path = "plan_group_tests.rs"]
mod group;

#[path = "plan_entity_tests.rs"]
mod entity;

#[path = "plan_answers_tests.rs"]
mod answers;

#[path = "plan_unit_path_tests.rs"]
mod unit_path;

#[path = "plan_scope_tests.rs"]
mod scope;

#[path = "plan_sole_entity_tests.rs"]
mod sole_entity;

#[path = "plan_setup_tests.rs"]
mod setup;

/// Roster facts (nationality, residence status, the dates and lists) land as first
/// records for a new person and fill or correct an existing person's record; a
/// cell the import could not read is left off and named, never refusing the row.
#[test]
fn roster_facts_come_in_with_the_person_and_change_only_what_differs() {
    let facts = |pairs: &[(&str, &str)]| -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    };
    let mut on_file = person("E-1", "Kim One", "ACTIVE");
    on_file.facts = facts(&[("nationality", "VN"), ("first_hire_date", "2015-03-02")]);
    let world = World::new(vec![on_file]);
    let mut known = row("f|r2", Some("E-1"), "Kim One");
    known.facts = facts(&[
        ("nationality", "VN"),
        ("first_hire_date", "2014-03-02"),
        ("residence_status", "E-9"),
    ]);
    let mut new = row("f|r3", Some("E-2"), "Park Bird");
    new.facts = facts(&[
        ("nationality", "VN"),
        ("qualifications", "[\"Electrician\"]"),
    ]);
    new.facts_unread = vec!["work_arrangement".into()];
    let plan = world.plan(&[known, new], &Decisions::default());
    assert_eq!(
        plan[0].outcome, "update",
        "a changed fact alone is an update"
    );
    assert!(plan[0].diff.is_empty());
    let changed: Vec<_> = plan[0]
        .facts
        .iter()
        .map(|f| (f.field.as_str(), f.from.as_deref(), f.to.as_str()))
        .collect();
    assert_eq!(
        changed,
        [
            ("first_hire_date", Some("2015-03-02"), "2014-03-02"),
            ("residence_status", None, "E-9"),
        ],
        "an equal value is not rewritten"
    );
    assert_eq!(plan[1].outcome, "insert");
    assert_eq!(plan[1].facts.len(), 2);
    assert!(plan[1].facts.iter().all(|f| f.from.is_none()));
    assert_eq!(plan[1].facts_unread, ["work_arrangement"]);
}

#[test]
fn a_refused_row_carries_no_facts() {
    let world = World::new(vec![]);
    let mut no_number = row("f|r2", None, "Park Bird");
    no_number.rrn_hmac_v2 = None;
    no_number.facts = [("nationality".to_owned(), "VN".to_owned())].into();
    let plan = &world.plan(&[no_number], &Decisions::default())[0];
    assert_eq!(plan.outcome, "refused");
    assert!(plan.facts.is_empty());
}

#[test]
fn a_residence_status_without_a_foreign_nationality_is_held_not_refused() {
    let mut korean = person("E-1", "Kim One", "ACTIVE");
    korean.facts = [("nationality".to_owned(), "KR".to_owned())].into();
    let world = World::new(vec![korean]);
    let mut known = row("f|r2", Some("E-1"), "Kim One");
    known.facts = [("residence_status".to_owned(), "E-9".to_owned())].into();
    let mut new = row("f|r3", Some("E-2"), "Park Bird");
    new.facts = [
        ("residence_status".to_owned(), "E-9".to_owned()),
        ("first_hire_date".to_owned(), "2030-01-01".to_owned()),
    ]
    .into();
    let plan = world.plan(&[known, new], &Decisions::default());
    assert_eq!(plan[0].outcome, "unchanged");
    assert_eq!(plan[0].facts_unread, ["residence_status"]);
    assert_eq!(plan[1].outcome, "insert");
    assert!(plan[1].facts.is_empty());
    assert_eq!(
        plan[1].facts_unread,
        ["first_hire_date", "residence_status"]
    );
}

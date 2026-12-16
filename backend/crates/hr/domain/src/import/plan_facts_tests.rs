// SPDX-License-Identifier: LicenseRef-Proprietary
use std::collections::BTreeMap;

use super::{World, person, row};
use crate::import::plan::Decisions;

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

/// A staged fact (personal email, home address, note) is planned whatever the record
/// holds: an equal value planned as unchanged would confirm a guess.
#[test]
fn a_staged_fact_is_planned_even_when_the_record_holds_it() {
    let mut on_file = person("E-1", "Kim One", "ACTIVE");
    on_file.facts = [("personal_email".to_owned(), "avery@example.com".to_owned())].into();
    let world = World::new(vec![on_file]);
    let mut known = row("f|r2", Some("E-1"), "Kim One");
    known.facts = [("personal_email".to_owned(), "avery@example.com".to_owned())].into();
    let plan = &world.plan(&[known], &Decisions::default())[0];
    assert_eq!(plan.outcome, "update");
    assert_eq!(plan.facts.len(), 1);
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! The form against the planner. The Korean form's own list words each plan exactly as
//! the code they stand for. A column the field catalogue makes required refuses or holds
//! a new person's row without it, and no other column does.

use super::{World, row};
use crate::import::cells::name_key;
use crate::import::form::form_columns;
use crate::import::plan::{Decisions, ImportRow};
use crate::import::tier::Tier;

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
    // A roster fact's list words reach the planner already read (the form tests read each one).
    let planned_here = |key: &str| !crate::import::facts::FACT_TARGETS.contains(&key);
    for column in
        (form_spec().columns.iter()).filter(|c| c.options.is_some() && planned_here(&c.key))
    {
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

/// A new person with the required columns only.
fn bare() -> ImportRow {
    ImportRow {
        source_key: "a".into(),
        sheet: "Employees".into(),
        row: 2,
        name: "Avery Stone".into(),
        name_key: name_key("Avery Stone"),
        rrn_hmac_v2: Some(b"rrn:a".to_vec()),
        hire_date: Some("2024-03-04".into()),
        ..ImportRow::default()
    }
}

fn held(row: ImportRow) -> bool {
    let plan = World::new(Vec::new()).plan(&[row], &Decisions::default());
    plan[0].outcome == "refused"
        || (plan[0].new_person.as_ref()).is_some_and(|p| !p.data_health_flags.is_empty())
}

#[test]
fn a_new_person_with_only_the_required_columns_is_neither_refused_nor_held() {
    assert!(!held(bare()));
}

#[test]
fn a_new_person_missing_any_required_column_is_refused_or_held() {
    for column in form_columns(false) {
        if column.tier != Tier::Required {
            continue;
        }
        let mut row = bare();
        match column.key {
            // The reader keeps a row without a name as raw data only; it never reaches the plan.
            "name" => continue,
            "rrn" => row.rrn_hmac_v2 = None,
            "hire_date" => row.hire_date = None,
            other => panic!("no planner check for the required column {other}"),
        }
        assert!(held(row), "{}", column.key);
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use time::{Date, Month};

use super::super::cells::{DateParseError, parse_employment_date, parse_import_date_checked};
use super::super::numbering::Numbering;
use super::super::plan::{Decisions, ImportRow, OnFile, PlanFacts};
use super::super::plan_rows::plan_rows;
use super::super::review::review_queue;

fn day(y: i32, m: u8, d: u8) -> Date {
    Date::from_calendar_date(y, Month::try_from(m).unwrap(), d).unwrap()
}

fn empty_row(key: &str) -> ImportRow {
    ImportRow {
        source_key: key.into(),
        sheet: "Sheet1".into(),
        row: 2,
        name: "Alex Kim".into(),
        name_key: "alexkim".into(),
        company: "Acme".into(),
        hire_date: Some("2026-12-01".into()),
        ..ImportRow::default()
    }
}

#[test]
fn parse_import_date_checked_distinguishes_two_digit_years() {
    assert_eq!(parse_import_date_checked("2026-03-04"), Ok(day(2026, 3, 4)));
    for raw in ["24-03-04", "24.03.04", "24/3/4"] {
        assert_eq!(
            parse_import_date_checked(raw),
            Err(DateParseError::TwoDigitYear),
            "{raw}"
        );
    }
    assert_eq!(
        parse_import_date_checked("2024-02-30"),
        Err(DateParseError::InvalidFormat)
    );
}

#[test]
fn pre_hire_not_issued_enforces_status_secondary_key_and_uniqueness() {
    let company_workplaces = BTreeMap::new();
    let units = BTreeMap::new();
    let unit_workplaces = BTreeMap::new();
    let workplaces = BTreeMap::new();
    let numbering = Numbering::default();
    let existing = [OnFile {
        id: uuid::Uuid::new_v4(),
        name: "Sam Park".into(),
        name_key: "sampark".into(),
        status: "PRE_HIRE".into(),
        birth_date: Some(day(1995, 5, 5)),
        id_type: Some("NOT_ISSUED".into()),
        ..OnFile::default()
    }];
    let facts = PlanFacts {
        company_workplaces: &company_workplaces,
        people: &existing,
        units: &units,
        unit_workplaces: &unit_workplaces,
        workplaces: &workplaces,
        today: day(2026, 11, 22),
        former_load_open: true,
        numbering: &numbering,
    };

    // Valid PRE_HIRE + NOT_ISSUED with birth_date
    let mut prehire = empty_row("r1");
    prehire.id_type = Some("NOT_ISSUED".into());
    prehire.birth_date = Some("1994-01-01".into());
    let plan = plan_rows(&[prehire.clone()], &facts, &Decisions::default());
    assert_eq!(plan[0].outcome, "insert");
    assert_eq!(
        plan[0]
            .new_person
            .as_ref()
            .and_then(|p| p.id_type.as_deref()),
        Some("NOT_ISSUED")
    );

    // ACTIVE + NOT_ISSUED refused
    let mut active = prehire.clone();
    active.hire_date = Some("2025-01-01".into());
    let plan = plan_rows(&[active], &facts, &Decisions::default());
    assert_eq!(plan[0].outcome, "refused");
    assert_eq!(plan[0].refusal_code, Some("not_issued_requires_pre_hire"));

    // NOT_ISSUED + RRN refused
    let mut with_rrn = prehire.clone();
    with_rrn.has_rrn = true;
    let plan = plan_rows(&[with_rrn], &facts, &Decisions::default());
    assert_eq!(plan[0].refusal_code, Some("not_issued_with_rrn"));

    // NOT_ISSUED without birth_date and without employee_number refused
    let mut missing_sec = empty_row("r2");
    missing_sec.id_type = Some("NOT_ISSUED".into());
    let plan = plan_rows(&[missing_sec], &facts, &Decisions::default());
    assert_eq!(
        plan[0].refusal_code,
        Some("not_issued_secondary_key_required")
    );

    // Duplicate in file for (name_key, birth_date) under NOT_ISSUED
    let mut dup_a = prehire;
    dup_a.name = "Kim Prehire".into();
    dup_a.name_key = "kimprehire".into();
    let mut dup_b = dup_a.clone();
    dup_b.source_key = "r3".into();
    dup_b.name = "KimPrehire".into();
    let plan = plan_rows(&[dup_a, dup_b], &facts, &Decisions::default());
    assert_eq!(plan[0].refusal_code, Some("duplicate_in_file"));
    assert_eq!(plan[1].refusal_code, Some("duplicate_in_file"));
}

#[test]
fn two_digit_year_surfaces_inline_cell_repair_and_resolves() {
    let company_workplaces = BTreeMap::new();
    let units = BTreeMap::new();
    let unit_workplaces = BTreeMap::new();
    let workplaces = BTreeMap::new();
    let numbering = Numbering::default();
    let facts = PlanFacts {
        company_workplaces: &company_workplaces,
        people: &[],
        units: &units,
        unit_workplaces: &unit_workplaces,
        workplaces: &workplaces,
        today: day(2026, 11, 22),
        former_load_open: true,
        numbering: &numbering,
    };

    let mut row = empty_row("r1");
    row.has_rrn = true;
    row.birth_date = Some("90-01-01".into());
    let planned = plan_rows(&[row.clone()], &facts, &Decisions::default());
    assert_eq!(planned[0].outcome, "refused");
    assert_eq!(planned[0].refusal_code, Some("two_digit_year"));
    assert_eq!(planned[0].refusal_field, Some("birth_date"));

    let cell = |_k: &str, f: &str| Some(format!("{f}_cell"));
    let queue = review_queue(&[row.clone()], &planned, &[], &cell);
    assert_eq!(queue.items[0].reason, "two_digit_year");
    assert_eq!(queue.items[0].expected_format, Some("YYYY-MM-DD"));
    assert_eq!(
        queue.items[0].resolution.as_ref().map(|r| r.decision),
        Some("cells")
    );

    let mut decisions = Decisions::default();
    decisions
        .cells
        .entry("r1".into())
        .or_default()
        .insert("birth_date".into(), "1990-01-01".into());
    let fixed = plan_rows(&[row], &facts, &decisions);
    assert_eq!(fixed[0].outcome, "insert");
    assert_eq!(
        fixed[0]
            .new_person
            .as_ref()
            .and_then(|p| p.birth_date.as_deref()),
        Some("1990-01-01")
    );
}

#[test]
fn domestic_residence_and_foreigner_reg_pairs_validate_cleanly() {
    let company_workplaces = BTreeMap::new();
    let units = BTreeMap::new();
    let unit_workplaces = BTreeMap::new();
    let workplaces = BTreeMap::new();
    let numbering = Numbering::default();
    let facts = PlanFacts {
        company_workplaces: &company_workplaces,
        people: &[],
        units: &units,
        unit_workplaces: &unit_workplaces,
        workplaces: &workplaces,
        today: day(2026, 11, 22),
        former_load_open: true,
        numbering: &numbering,
    };

    let mut ok_row = empty_row("r1");
    ok_row.has_rrn = true;
    ok_row.hire_date = Some("2025-01-01".into());
    ok_row.id_type = Some("DOMESTIC_RESIDENCE".into());
    ok_row.inferred_id_type = Some("ARC".into());
    let planned = plan_rows(&[ok_row], &facts, &Decisions::default());
    assert_eq!(planned[0].outcome, "insert");
    assert_eq!(
        planned[0]
            .new_person
            .as_ref()
            .and_then(|p| p.id_type.as_deref()),
        Some("DOMESTIC_RESIDENCE")
    );

    let mut alias_row = empty_row("r2");
    alias_row.has_rrn = true;
    alias_row.hire_date = Some("2025-01-01".into());
    alias_row.id_type = Some("FOREIGNER_REG".into());
    alias_row.inferred_id_type = Some("ARC".into());
    let planned = plan_rows(&[alias_row], &facts, &Decisions::default());
    assert_eq!(
        planned[0]
            .new_person
            .as_ref()
            .and_then(|p| p.id_type.as_deref()),
        Some("ARC")
    );

    let mut bad_pair = empty_row("r3");
    bad_pair.hire_date = Some("2025-01-01".into());
    bad_pair.id_type = Some("RRN".into());
    bad_pair.inferred_id_type = Some("ARC".into());
    let planned = plan_rows(&[bad_pair], &facts, &Decisions::default());
    assert_eq!(planned[0].refusal_code, Some("id_type_rrn_mismatch"));
}

#[test]
fn regression_yymmdd_and_pre_1900_dates_refused_in_dry_run_plan() {
    let company_workplaces = BTreeMap::new();
    let units = BTreeMap::new();
    let unit_workplaces = BTreeMap::new();
    let workplaces = BTreeMap::new();
    let numbering = Numbering::default();
    let facts = PlanFacts {
        company_workplaces: &company_workplaces,
        people: &[],
        units: &units,
        unit_workplaces: &unit_workplaces,
        workplaces: &workplaces,
        today: day(2026, 11, 22),
        former_load_open: true,
        numbering: &numbering,
    };

    let mut yymmdd_row = empty_row("r_yymmdd");
    yymmdd_row.hire_date = Some("240304".into());
    yymmdd_row.birth_date = Some("010101".into());
    let plan = plan_rows(&[yymmdd_row], &facts, &Decisions::default());
    assert_eq!(plan[0].outcome, "refused");
    assert_eq!(plan[0].refusal_code, Some("two_digit_year"));
    assert_eq!(plan[0].refusal_field, Some("hire_date"));

    let mut floor_row = empty_row("r_0024");
    floor_row.hire_date = Some("2029-01-01".into());
    floor_row.birth_date = Some("0024-01-01".into());
    let plan = plan_rows(&[floor_row], &facts, &Decisions::default());
    assert_eq!(plan[0].outcome, "refused");
    assert_eq!(plan[0].refusal_code, Some("invalid_date"));
}

#[test]
fn regression_case_insensitive_not_issued_uniqueness_and_no_active_poisoning() {
    let company_workplaces = BTreeMap::new();
    let units = BTreeMap::new();
    let unit_workplaces = BTreeMap::new();
    let workplaces = BTreeMap::new();
    let numbering = Numbering::default();
    let existing = [OnFile {
        id: uuid::Uuid::new_v4(),
        name: "Alex Kim".into(),
        name_key: "alexkim".into(),
        status: "PRE_HIRE".into(),
        birth_date: Some(day(1995, 5, 5)),
        id_type: Some("NOT_ISSUED".into()),
        ..OnFile::default()
    }];
    let facts = PlanFacts {
        company_workplaces: &company_workplaces,
        people: &existing,
        units: &units,
        unit_workplaces: &unit_workplaces,
        workplaces: &workplaces,
        today: day(2026, 11, 22),
        former_load_open: true,
        numbering: &numbering,
    };

    // Case-insensitive conflict against on-file PRE_HIRE NOT_ISSUED
    let mut lower_on_file = empty_row("r_case_on_file");
    lower_on_file.employee_number = Some("PRE-NEW".into());
    lower_on_file.name = "alex kim".into();
    lower_on_file.birth_date = Some("1995-05-05".into());
    lower_on_file.id_type = Some("NOT_ISSUED".into());
    let plan = plan_rows(&[lower_on_file], &facts, &Decisions::default());
    assert_eq!(plan[0].outcome, "refused");
    assert_eq!(plan[0].refusal_code, Some("duplicate_in_file"));

    // Case-insensitive conflict within the same file
    let mut a = empty_row("r_a");
    a.name = "John Doe".into();
    a.name_key = "johndoe".into();
    a.birth_date = Some("1996-06-06".into());
    a.id_type = Some("NOT_ISSUED".into());
    let mut b = a.clone();
    b.source_key = "r_b".into();
    b.name = "john doe".into();
    let plan = plan_rows(&[a, b], &facts, &Decisions::default());
    assert_eq!(plan[0].refusal_code, Some("duplicate_in_file"));
    assert_eq!(plan[1].refusal_code, Some("duplicate_in_file"));

    // Invalid ACTIVE + NOT_ISSUED must NOT poison a valid PRE_HIRE + NOT_ISSUED row
    let mut valid_prehire = empty_row("r_valid_prehire");
    valid_prehire.name = "Jane Roe".into();
    valid_prehire.name_key = "janeroe".into();
    valid_prehire.hire_date = Some("2029-01-01".into());
    valid_prehire.birth_date = Some("1997-07-07".into());
    valid_prehire.id_type = Some("NOT_ISSUED".into());

    let mut invalid_active = valid_prehire.clone();
    invalid_active.source_key = "r_bad_active".into();
    invalid_active.hire_date = Some("2025-01-01".into());

    let plan = plan_rows(
        &[valid_prehire, invalid_active],
        &facts,
        &Decisions::default(),
    );
    assert_eq!(plan[0].outcome, "insert");
    assert_eq!(plan[0].refusal_code, None);
    assert_eq!(plan[1].outcome, "refused");
    assert_eq!(plan[1].refusal_code, Some("not_issued_requires_pre_hire"));
}

fn facts_on<'a>(
    today: Date,
    people: &'a [OnFile],
    maps: &'a (
        BTreeMap<String, Vec<uuid::Uuid>>,
        BTreeMap<uuid::Uuid, uuid::Uuid>,
        Numbering,
    ),
) -> PlanFacts<'a> {
    PlanFacts {
        company_workplaces: &maps.0,
        people,
        units: &maps.0,
        unit_workplaces: &maps.1,
        workplaces: &maps.0,
        today,
        former_load_open: true,
        numbering: &maps.2,
    }
}

#[test]
fn an_employment_date_reads_a_two_digit_year_in_the_nearest_past_century() {
    let today = day(2026, 12, 14);
    let read = |raw: &str| parse_employment_date(raw, today);
    assert_eq!(read("98.03.02"), Ok((day(1998, 3, 2), true)));
    assert_eq!(read("05-07-01"), Ok((day(2005, 7, 1), true)));
    assert_eq!(read("24. 3. 4."), Ok((day(2024, 3, 4), true)));
    // A pre-hire starting within the month ahead stays this century.
    assert_eq!(read("27/01/05"), Ok((day(2027, 1, 5), true)));
    // Further ahead is the last century, back to 80 years.
    assert_eq!(read("47.01.01"), Ok((day(1947, 1, 1), true)));
    // Neither century fits: still the fix-in-place question.
    for raw in ["27.02.01", "45.12.31"] {
        assert_eq!(read(raw), Err(DateParseError::TwoDigitYear), "{raw}");
    }
    // Only the separated spellings are read; the compact one stays a question.
    assert_eq!(read("240304"), Err(DateParseError::TwoDigitYear));
    assert_eq!(read("23.02.30"), Err(DateParseError::InvalidFormat));
    assert_eq!(read("2005-07-01"), Ok((day(2005, 7, 1), false)));
}

#[test]
fn a_two_digit_hire_year_is_read_and_shown_for_review_not_refused() {
    let maps = (BTreeMap::new(), BTreeMap::new(), Numbering::default());
    let facts = facts_on(day(2026, 12, 14), &[], &maps);
    let mut row = empty_row("r1");
    row.has_rrn = true;
    row.hire_date = Some("95.01.03".into());
    row.exit_date = Some("98.03.02".into());
    let planned = plan_rows(&[row.clone()], &facts, &Decisions::default());
    assert_eq!(
        planned[0].outcome, "insert",
        "{:?}",
        planned[0].refusal_code
    );
    let person = planned[0].new_person.as_ref().unwrap();
    assert_eq!(person.hire_date.as_deref(), Some("1995-01-03"));
    assert_eq!(person.exit_date.as_deref(), Some("1998-03-02"));

    let cell = |_k: &str, f: &str| Some(format!("{f}_cell"));
    let queue = review_queue(&[row.clone()], &planned, &[], &cell);
    assert_eq!(queue.blocking, 0);
    let read: Vec<_> = queue
        .items
        .iter()
        .filter(|i| i.reason == "two_digit_year_read")
        .collect();
    assert_eq!(read.len(), 2);
    for (item, field) in read.iter().zip(["hire_date", "exit_date"]) {
        assert!(!item.blocking);
        assert_eq!(item.field, Some(field));
        assert_eq!(item.value, None, "the date read stays on the row");
        assert_eq!(item.expected_format, Some("YYYY-MM-DD"));
        assert_eq!(item.resolution.as_ref().map(|r| r.decision), Some("cells"));
    }

    // A typed four-digit date clears the note.
    let mut decisions = Decisions::default();
    let typed = decisions.cells.entry("r1".into()).or_default();
    typed.insert("hire_date".into(), "1995-01-03".into());
    typed.insert("exit_date".into(), "1998-03-02".into());
    let fixed = plan_rows(&[row.clone()], &facts, &decisions);
    let queue = review_queue(&[row], &fixed, &[], &cell);
    assert!(
        queue
            .items
            .iter()
            .all(|i| i.reason != "two_digit_year_read")
    );
}

#[test]
fn a_two_digit_year_neither_century_fits_stays_a_fix_in_place_question() {
    let maps = (BTreeMap::new(), BTreeMap::new(), Numbering::default());
    let facts = facts_on(day(2026, 12, 14), &[], &maps);
    let mut row = empty_row("r1");
    row.has_rrn = true;
    row.hire_date = Some("30.01.01".into());
    let planned = plan_rows(&[row.clone()], &facts, &Decisions::default());
    assert_eq!(planned[0].refusal_code, Some("two_digit_year"));
    assert_eq!(planned[0].refusal_field, Some("hire_date"));
    let queue = review_queue(&[row], &planned, &[], &|_: &str, _: &str| None);
    assert_eq!(queue.items[0].reason, "two_digit_year");
    assert!(queue.items[0].blocking);
}

#[test]
fn a_two_digit_birth_year_is_never_read() {
    let maps = (BTreeMap::new(), BTreeMap::new(), Numbering::default());
    let facts = facts_on(day(2026, 12, 14), &[], &maps);
    let mut row = empty_row("r1");
    row.has_rrn = true;
    row.birth_date = Some("79.04.12".into());
    let planned = plan_rows(&[row], &facts, &Decisions::default());
    assert_eq!(planned[0].refusal_code, Some("two_digit_year"));
    assert_eq!(planned[0].refusal_field, Some("birth_date"));
}

#[test]
fn a_second_import_of_a_two_digit_hire_year_is_unchanged_and_quiet() {
    let maps = (BTreeMap::new(), BTreeMap::new(), Numbering::default());
    let on_file = [OnFile {
        id: uuid::Uuid::new_v4(),
        employee_number: Some("E-1".into()),
        name: "Alex Kim".into(),
        name_key: "alexkim".into(),
        status: "ACTIVE".into(),
        company: "Acme".into(),
        period_starts: vec![day(2005, 7, 1)],
        ..OnFile::default()
    }];
    let facts = facts_on(day(2026, 12, 14), &on_file, &maps);
    let mut row = empty_row("r1");
    row.employee_number = Some("E-1".into());
    row.hire_date = Some("05.07.01".into());
    let planned = plan_rows(&[row.clone()], &facts, &Decisions::default());
    assert_eq!(
        planned[0].outcome, "unchanged",
        "{:?}",
        planned[0].refusal_code
    );
    let queue = review_queue(&[row], &planned, &[], &|_: &str, _: &str| None);
    assert!(
        queue
            .items
            .iter()
            .all(|i| i.reason != "two_digit_year_read")
    );
}

#[test]
fn a_pending_hire_with_a_two_digit_year_is_checked_for_duplicates_like_any_other() {
    let maps = (BTreeMap::new(), BTreeMap::new(), Numbering::default());
    let facts = facts_on(day(2026, 12, 14), &[], &maps);
    let mut a = empty_row("r1");
    a.id_type = Some("NOT_ISSUED".into());
    a.birth_date = Some("1994-01-01".into());
    a.hire_date = Some("27.01.05".into());
    let mut b = a.clone();
    b.source_key = "r2".into();
    let planned = plan_rows(&[a, b], &facts, &Decisions::default());
    for row in &planned {
        assert_eq!(row.refusal_code, Some("duplicate_in_file"));
        assert_eq!(row.refusal_field, Some("birth_date"));
    }
}

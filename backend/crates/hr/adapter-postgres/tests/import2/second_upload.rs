// SPDX-License-Identifier: LicenseRef-Proprietary
//! What uploading the form again does to people already recorded, as its guide states it: an
//! empty cell deletes nothing, a person the file leaves out stays as they are, and before
//! go-live a person it names takes the file's job, position, mobile phone, end dates and roster
//! facts while every other column changes nothing on them and is named in the trial run.

use console_entity_adapter_postgres::PgEntityStore;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::form::{Again, MARKER_SHEET, form_columns, form_spec, marker_rows};
use console_hr_domain::import::grid::GridSheet;
use console_hr_domain::import::names::answer_key;
use console_hr_domain::import::plan::{Decisions, ImportRow, PlannedRow};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

use crate::file_place::{ENTITY, department, entity};
use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{Importer, decisions, importer, table};
use crate::setup_removal_holds::sibling;
use crate::shared;

/// The form's roster with `people`'s cells by field key, the name first, each with a made-up
/// registration number.
pub(super) fn roster(people: &[&[(&str, &str)]]) -> GridSheet {
    let columns = form_columns(false);
    let headers: Vec<&str> = columns.iter().map(|c| c.header.as_str()).collect();
    let mut rows: Vec<Vec<String>> = (people.iter())
        .map(|cells| {
            for (key, _) in *cells {
                assert!(columns.iter().any(|c| c.key == *key), "{key}");
            }
            let cell = |key: &str| cells.iter().find(|(k, _)| *k == key).map_or("", |c| c.1);
            columns.iter().map(|c| cell(c.key).to_owned()).collect()
        })
        .collect();
    let rrn = columns.iter().position(|c| c.key == "rrn").unwrap();
    for row in &mut rows {
        row[rrn] = synthetic_rrn(&row[0]);
    }
    let rows: Vec<Vec<&str>> = (rows.iter())
        .map(|row| row.iter().map(String::as_str).collect())
        .collect();
    let all: Vec<&[&str]> = std::iter::once(headers.as_slice())
        .chain(rows.iter().map(Vec::as_slice))
        .collect();
    table("Employees", 0, &all)
}

/// Everything the record holds on each person, by employee number.
async fn recorded(i: &Importer) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_object_agg(e.employee_number, jsonb_build_object( \
           'person', to_jsonb(e) - 'updated_at', \
           'profile', to_jsonb(p) - 'updated_at', \
           'facts', to_jsonb(f) - '{updated_at,version}'::text[], \
           'register', to_jsonb(r) - '{updated_at,version}'::text[], \
           'address', (SELECT a.road_addr_part1 FROM employee_addresses a WHERE a.id = r.address_id))) \
         FROM employees e \
         LEFT JOIN employee_employment_profiles p ON p.employee_id = e.id \
         LEFT JOIN employee_personal_facts f ON f.org_id = e.org_id AND f.employee_id = e.id \
         LEFT JOIN employee_register_facts r ON r.org_id = e.org_id AND r.employee_id = e.id \
         WHERE e.org_id = $1",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

pub(super) const FIRST: &[(&str, &str)] = &[
    ("name", "Synthetic One"),
    ("employee_number", "S-1"),
    ("hire_date", "2024-03-04"),
    ("org_unit", "Sales"),
    ("employment_type", "Contract"),
    ("job", "Selling"),
    ("position", "Staff"),
    ("phone", "010-1234-5678"),
    ("contract_end_date", "2027-03-03"),
    ("probation_end_date", "2024-06-03"),
    ("nationality", "Vietnam"),
    ("residence_status", "E-9"),
    ("first_hire_date", "2019-03-02"),
    ("leave_base_date", "2024-03-04"),
    ("leave_settlement_basis", "Fiscal year"),
    ("work_arrangement", "Rotation"),
    ("qualifications", "Forklift operator, Welder"),
    ("severance_interim_date", "2023-12-31"),
    ("address", "Seoul Gangnam-gu Teheran-ro 1"),
    ("personal_email", "one@example.com"),
    ("register_note", "Prefers nights"),
];
pub(super) const SECOND: &[(&str, &str)] = &[
    ("name", "Synthetic Two"),
    ("employee_number", "S-2"),
    ("hire_date", "2023-01-02"),
    ("org_unit", "Sales"),
    ("job", "Selling"),
];

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_upload_deletes_nothing_and_changes_only_what_the_guide_names(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    i.unit("Sales").await;
    i.unit("Ops").await;
    i.load("first.xlsx", &[roster(&[FIRST, SECOND])], decisions())
        .await;
    let before = recorded(&i).await;
    // Nothing the first file gave is missing, so an emptied value below would show.
    let one = &before["S-1"];
    assert_eq!(one["profile"]["contract_end_date"], "2027-03-03", "{one}");
    assert_eq!(one["profile"]["phone_e164"], "+821012345678", "{one}");
    assert_eq!(one["facts"]["qualifications"].as_array().unwrap().len(), 2);
    assert_eq!(one["register"]["register_note"], "Prefers nights", "{one}");

    // The same person with every cell but the identifying ones empty; the other left out.
    let bare = &FIRST[..3];
    i.load("second.xlsx", &[roster(&[bare])], decisions()).await;
    assert_eq!(recorded(&i).await, before);

    // The same person with every cell changed.
    let changed: &[(&str, &str)] = &[
        ("name", "Synthetic One"),
        ("employee_number", "S-1"),
        ("hire_date", "2024-03-04"),
        ("workplace", "Another site"),
        ("org_unit", "Ops"),
        ("employment_status", "On leave"),
        ("employment_type", "Regular"),
        ("job", "Buying"),
        ("position", "Manager"),
        ("phone", "010-9999-0000"),
        ("contract_end_date", "2028-03-03"),
        ("probation_end_date", "2024-09-03"),
        ("leave_start_date", "2026-09-01"),
        ("leave_type", "Other"),
        ("nationality", "Nepal"),
        ("residence_status", "F-4"),
        ("first_hire_date", "2018-03-02"),
        ("leave_base_date", "2024-01-01"),
        ("leave_settlement_basis", "Hire date"),
        ("work_arrangement", "Weekly"),
        ("qualifications", "Electrician"),
        ("severance_interim_date", "2022-12-31"),
        ("register_note", "Prefers days"),
    ];
    let sheet = roster(&[changed]);
    let run = (i.preview("third.xlsx", &[sheet], &WorkbookMappingRequest::default()))
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    let named = |list: &str| -> Vec<String> {
        let mut fields: Vec<String> = (row[list].as_array().unwrap().iter())
            .map(|f| f["field"].as_str().unwrap().to_owned())
            .collect();
        fields.sort();
        fields
    };
    // What differs and is not written is named in the review, with the flow that does it.
    assert_eq!(
        named("deferred"),
        [
            "employment_status",
            "employment_type",
            "leave_start_date",
            "leave_type",
            "org_unit",
            "workplace",
        ],
        "{row}"
    );
    let phone = (plan.review.items.iter()).any(|item| item.reason == "phone_unstored");
    assert!(!phone, "{:?}", plan.review.items);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let after = recorded(&i).await;
    assert_eq!(
        after["S-2"], before["S-2"],
        "the file leaves this person out"
    );
    let (was, now) = (&before["S-1"], &after["S-1"]);
    let differs = |part: &str| -> Vec<String> {
        let now = now[part].as_object().unwrap();
        (now.iter().filter(|(key, value)| was[part][*key] != **value))
            .map(|(key, _)| key.clone())
            .collect()
    };
    assert_eq!(differs("person"), ["job", "position"], "{now}");
    let mut profile = differs("profile");
    profile.sort();
    let written = ["contract_end_date", "phone_e164", "probation_end_date"];
    assert_eq!(profile, written, "{now}");
    // Every column from nationality to the note but the two this uploader may not read.
    let mut facts = [differs("facts"), differs("register")].concat();
    facts.sort();
    let columns = form_columns(false);
    let from = columns.iter().position(|c| c.key == "nationality").unwrap();
    let mut named: Vec<_> = (columns[from..].iter().map(|c| c.key))
        .filter(|key| !["address", "personal_email"].contains(key))
        .collect();
    named.sort_unstable();
    assert_eq!(facts, named);
}

/// What the trial run says of each row: `(row, reason, field or cell)`.
fn said(
    plan: &console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary,
) -> Vec<String> {
    let mut said: Vec<String> = (plan.review.items.iter())
        .filter(|item| !item.blocking && item.reason != "employee_number_missing")
        .map(|item| {
            let at = item.field.or(item.cell.as_deref()).unwrap_or("-");
            format!("{} {}:{at}", item.row.unwrap_or_default(), item.reason)
        })
        .collect();
    said.sort();
    said
}

/// A first import that leaves a cell out names it: columns that need another one, and an email or
/// a note that does not read.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_new_persons_cells_that_are_left_out_are_named(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    let people: &[&[(&str, &str)]] = &[
        &[
            ("name", "Synthetic One"),
            ("hire_date", "2024-03-04"),
            ("contract_end_date", "2027-03-03"),
            ("leave_start_date", "2026-09-01"),
        ],
        &[
            ("name", "Synthetic Two"),
            ("hire_date", "2024-03-04"),
            ("employment_type", "Regular"),
            ("nationality", "Atlantis"),
            ("personal_email", "not an email"),
            ("register_note", "Card 900101-1234567"),
        ],
    ];
    // The form's own workbook: its marker maps the note even with a number in it.
    let marker: Vec<Vec<String>> = marker_rows(false);
    let marker: Vec<Vec<&str>> = (marker.iter())
        .map(|row| row.iter().map(String::as_str).collect())
        .collect();
    let marker: Vec<&[&str]> = marker.iter().map(Vec::as_slice).collect();
    let sheets = [roster(people), table(MARKER_SHEET, 0, &marker)];
    let run = (i.preview_unconfirmed("f.xlsx", &sheets, &WorkbookMappingRequest::default()))
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let columns = form_columns(false);
    let cell = |key: &str| {
        let at = columns.iter().position(|c| c.key == key).unwrap();
        console_hr_domain::import::grid::cell_ref(u32::try_from(at).unwrap(), 2)
    };
    let mut expected = vec![
        "2 deferred_change:contract_end_date".to_owned(),
        "2 deferred_change:leave_start_date".to_owned(),
        "3 fact_invalid:nationality".to_owned(),
        format!("3 fact_invalid:{}", cell("personal_email")),
        format!("3 fact_invalid:{}", cell("register_note")),
    ];
    expected.sort();
    assert_eq!(said(&plan), expected);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
}

/// Somebody who came in with a name and a hire date alone: the second upload records the first
/// registration number and employment type, and names the place it does not fill in.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_upload_says_what_it_fills_in_and_what_it_does_not(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    let person = sqlx::query_scalar::<_, uuid::Uuid>(
        "INSERT INTO employees (org_id, name, company, employee_number, employment_status, hire_date, source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'Synthetic Bare', 'x', 'B-1', 'ACTIVE', '2024-03-04', 'f', 's', 1, 'bare') RETURNING id",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    let filled: &[(&str, &str)] = &[
        ("name", "Synthetic Bare"),
        ("employee_number", "B-1"),
        ("hire_date", "2024-03-04"),
        ("workplace", "Another site"),
        ("employment_type", "Regular"),
    ];
    let run = (i.preview(
        "f.xlsx",
        &[roster(&[filled])],
        &WorkbookMappingRequest::default(),
    ))
    .await
    .unwrap()
    .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let row = &plan.rows[0];
    assert_eq!(
        (row.outcome, row.staged_facts.as_slice()),
        ("update", &["rrn".to_owned()][..])
    );
    let held: Vec<_> = row.deferred.iter().map(|d| (d.field, d.route)).collect();
    assert_eq!(held, [("workplace", "placement")]);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let now: (Option<String>, i64) = sqlx::query_as(
        "SELECT (SELECT employment_type FROM employee_employment_profiles WHERE employee_id = $1), \
                (SELECT count(*) FROM employee_rrn WHERE employee_id = $1)",
    )
    .bind(person)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(now, (Some("REGULAR".into()), 1));
}

/// The uploader's own row: what the import does not write on it is held for someone else, never
/// called unreadable. The first registration number is recorded as for anyone.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_uploaders_own_facts_are_held_for_someone_else(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    sqlx::query(
        "WITH own AS (INSERT INTO employees (org_id, name, company, employee_number, employment_status, hire_date, source_filename, source_sheet, source_row, source_key) \
           VALUES ($1, 'Synthetic Own', 'x', 'B-1', 'ACTIVE', '2024-03-04', 'f', 's', 1, 'own') RETURNING id) \
         UPDATE users SET employee_id = own.id FROM own WHERE users.id = $2",
    )
    .bind(i.org())
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();
    let own: &[(&str, &str)] = &[
        ("name", "Synthetic Own"),
        ("employee_number", "B-1"),
        ("hire_date", "2024-03-04"),
        ("nationality", "Japan"),
        ("address", "Seoul Gangnam-gu Teheran-ro 1"),
    ];
    let run = (i.preview(
        "f.xlsx",
        &[roster(&[own])],
        &WorkbookMappingRequest::default(),
    ))
    .await
    .unwrap()
    .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let row = &plan.rows[0];
    let held: Vec<_> = (row.deferred.iter())
        .map(|d| (d.field, d.to.as_deref(), d.route))
        .collect();
    assert_eq!(
        held,
        [
            ("nationality", Some("JP"), "own_record"),
            ("address", None, "own_record")
        ]
    );
    assert_eq!(
        (row.outcome, row.staged_facts.as_slice()),
        ("update", &["rrn".to_owned()][..])
    );
    assert_eq!(
        said(&plan),
        ["2 deferred_change:address", "2 deferred_change:nationality",]
    );
    i.apply(run, &plan.dry_run_digest).await.unwrap();
}

/// The guide's word for a home address, an email and a note, which the planner weighs apart, is
/// what the import does with them: over a recorded value, and where none is recorded.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_address_an_email_and_a_note_do_what_the_guide_says(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    i.unit("Sales").await;
    i.load("first.xlsx", &[roster(&[FIRST, SECOND])], decisions())
        .await;
    let before = recorded(&i).await;
    let given = [
        ("address", "Seoul Jongno-gu Jong-ro 2"),
        ("personal_email", "two@example.com"),
        ("register_note", "Prefers days"),
    ];
    let one = [&FIRST[..3], &given].concat();
    let two = [&SECOND[..3], &given].concat();
    i.load("second.xlsx", &[roster(&[&one, &two])], decisions())
        .await;
    let after = recorded(&i).await;
    for (key, at) in [
        ("address", "/address"),
        ("personal_email", "/facts/personal_email"),
        ("register_note", "/register/register_note"),
    ] {
        let changed = |number: &str| before[number].pointer(at) != after[number].pointer(at);
        let column = form_spec().columns.iter().find(|c| c.key == key).unwrap();
        let does = match (changed("S-1"), changed("S-2")) {
            (true, true) => Again::Changes,
            (false, true) => Again::Once,
            (false, false) => Again::Stays,
            (true, false) => panic!("{key}: only a recorded value is written"),
        };
        assert_eq!(does, column.again, "{key}");
    }
}

const TOWER: &str = "The tower";
const FORCE: &str = "Field force";

/// A roster of people of [`ENTITY`], by its registration number: name, employee number, number,
/// workplace, department.
fn placed(people: &[[&str; 5]]) -> GridSheet {
    let header = [
        "name",
        "employee_number",
        "company_brn",
        "workplace",
        "org_unit",
        "company",
        "hire_date",
    ];
    let rows: Vec<Vec<&str>> = (people.iter())
        .map(|person| [&person[..], &[ENTITY, "2024-03-04"]].concat())
        .collect();
    let all: Vec<&[&str]> = std::iter::once(&header[..])
        .chain(rows.iter().map(Vec::as_slice))
        .collect();
    table("Employees", 0, &all)
}

const ONE: [&str; 5] = ["Synthetic One", "S-1", "000-81-00009", TOWER, FORCE];
const OTHER: [&str; 5] = ["Synthetic Two", "S-2", "000-81-00071", TOWER, FORCE];
const NEW: [&str; 5] = ["Synthetic New", "S-3", "000-81-00009", TOWER, FORCE];

/// A company's head office and its sales department.
type Office = (Uuid, Uuid);

/// The two texts of a person's row answered to mean `(workplace, department)`.
fn answered(answers: &mut Decisions, person: [&str; 5], (at, unit): (Option<Uuid>, Option<Uuid>)) {
    let row = ImportRow {
        company: ENTITY.into(),
        company_brn: Some(person[2].into()),
        workplace: Some(TOWER.into()),
        ..ImportRow::default()
    };
    (answers.workplace_map).insert(answer_key(&row, TOWER, false), at);
    (answers.unit_map).insert(answer_key(&row, FORCE, true), unit);
}

/// Two companies of one name, each with a head office, and a person of each put there by hand,
/// in Sales: no place has the names the file uses.
async fn placed_by_hand(i: &Importer) -> (PgEntityStore, [Office; 2]) {
    let mut answers = decisions();
    let mut offices = Vec::new();
    let mut entities = None;
    for (person, crn) in [(ONE, "000211-0006241"), (OTHER, "000211-0006259")] {
        let (office, store) = entity(i, (ENTITY, crn, person[2]), "Head Office").await;
        let sales = department(i, &store, "Sales", office).await;
        answered(&mut answers, person, (Some(office), Some(sales)));
        offices.push((office, sales));
        entities = Some(store);
    }
    i.load("first.xlsx", &[placed(&[ONE, OTHER])], answers)
        .await;
    let mut at: Vec<(String, Option<Uuid>, Uuid)> = sqlx::query_as(
        "SELECT e.employee_number, e.org_unit_id, a.workplace_id FROM employees e \
         JOIN employment_assignments a ON a.employee_id = e.id WHERE e.org_id = $1",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    at.sort();
    let [one, other] = [offices[0], offices[1]];
    let expected = [("S-1", one), ("S-2", other)].map(|(n, (w, u))| (n.to_owned(), Some(u), w));
    assert_eq!(at, expected);
    (entities.unwrap(), [one, other])
}

/// The trial run of `people` once more: `(field, on file, in the file)` of what is named for each
/// person, and where the new one lands.
async fn again(
    i: &Importer,
    people: &[[&str; 5]],
    answers: Decisions,
) -> (Vec<Vec<String>>, Option<Uuid>) {
    let sheet = placed(people);
    let run = (i.preview("again.xlsx", &[sheet], &WorkbookMappingRequest::default()))
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, answers).await;
    let named = |row: &PlannedRow| -> Vec<String> {
        let side = |side: &Option<String>| side.clone().unwrap_or_default();
        (row.deferred.iter())
            .map(|d| format!("{}: {} -> {}", d.field, side(&d.from), side(&d.to)))
            .collect()
    };
    let new = (plan.rows.iter()).find_map(|row| row.new_person.as_ref()?.workplace_id);
    let known = plan.rows.iter().filter(|row| row.employee_id.is_some());
    (known.map(named).collect(), new)
}

const FORCED: &str = "org_unit: Sales -> Field force";
const TOWERED: &str = "workplace: Head Office -> The tower";

/// A department and a workplace the operator chose once are what the texts mean on that legal
/// entity's rows: the same file again lists no change, and still places nobody new by itself.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_place_chosen_by_hand_is_no_change_on_the_next_upload(pool: PgPool) {
    let i = importer(pool).await;
    let (_, [(office, _), _]) = placed_by_hand(&i).await;
    let nothing: [Vec<String>; 2] = [vec![], vec![]];
    let (known, _) = again(&i, &[ONE, OTHER], decisions()).await;
    assert_eq!(known, nothing);
    // Before go-live the new person's workplace is registered under the text, which means it now.
    let (known, new) = again(&i, &[ONE, OTHER, NEW], decisions()).await;
    assert_eq!(known, [vec![TOWERED.to_owned()], vec![]]);
    assert!(new.is_some_and(|new| new != office), "{new:?}");
    // After it nothing is, and the new person's is asked about.
    i.operating().await;
    let (known, new) = again(&i, &[ONE, OTHER, NEW], decisions()).await;
    assert_eq!((known, new), (nothing.to_vec(), None));
}

/// What a text means today goes before what it was answered with once: another answer in this run,
/// then a workplace and a department registered under it since, before go-live and after. The
/// company of the same name keeps its own.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_text_that_means_another_place_today_is_named(pool: PgPool) {
    let i = importer(pool).await;
    let (store, [(office, sales), _]) = placed_by_hand(&i).await;
    let annex = sibling(&i, office, "Annex").await;
    let ops = department(&i, &store, "Ops", office).await;
    let says = |at: Uuid, unit: Uuid| {
        let mut answers = decisions();
        answered(&mut answers, ONE, (Some(at), Some(unit)));
        answers
    };
    let named = async |answers| again(&i, &[ONE, OTHER], answers).await.0;
    let nothing: [Vec<String>; 2] = [vec![], vec![]];
    let both = [vec![FORCED.to_owned(), TOWERED.to_owned()], vec![]];
    assert_eq!(named(says(office, sales)).await, nothing);
    assert_eq!(named(says(annex, ops)).await, both);
    sibling(&i, office, TOWER).await;
    department(&i, &store, FORCE, office).await;
    for live in [false, true] {
        if live {
            i.operating().await;
        }
        assert_eq!(named(decisions()).await, both, "live: {live}");
        assert_eq!(named(says(annex, ops)).await, both, "live: {live}");
        // This run's answer goes before the name too.
        assert_eq!(named(says(office, sales)).await, nothing, "live: {live}");
    }
}

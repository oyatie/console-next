// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two legal entities that each have a workplace of the same name: a roster naming each
//! person's entity places them at their own entity's head office once each entity is
//! confirmed, and the standard form, downloaded and filled in, comes back with no
//! mapping question at all. People and numbers are synthetic.

use std::io::Cursor;

use console_hr_adapter_postgres::import::form_book::write_form;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::form::form_columns;
use console_hr_domain::import::grid::{Cell, GridRow, GridSheet};
use console_hr_domain::import::plan::Decisions;
use console_platform_excel::umya_spreadsheet::{self, reader};
use sqlx::PgPool;
use uuid::Uuid;

use crate::file_place::{ENTITY, department, entity};
use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{Importer, importer, table};

const HEAD: &str = "Head Office";
/// `(name, corporate no., business no.)`, as the entity fixture registers one.
type Registered = (String, &'static str, &'static str);

/// Two certified corporations, each with the two departments of its head office. A
/// corporation is offered as an employer only under a Hangul name, so the second is
/// named after the fixture's.
fn entities() -> [(Registered, [&'static str; 2]); 2] {
    [
        (
            (ENTITY.to_owned(), "000211-0006241", "000-81-00009"),
            ["Sales", "Finance"],
        ),
        (
            (format!("{ENTITY} 2"), "000211-0006259", "000-81-00071"),
            ["Engineering", "Production"],
        ),
    ]
}

/// Each entity's head office and its departments.
async fn two_entities(i: &Importer) -> Vec<(Uuid, [Uuid; 2])> {
    let mut out = Vec::new();
    for ((name, crn, brn), teams) in entities() {
        let (head, store) = entity(i, (&name, crn, brn), HEAD).await;
        let first = department(i, &store, teams[0], head).await;
        let second = department(i, &store, teams[1], head).await;
        out.push((head, [first, second]));
    }
    out
}

/// Each person: `(name, entity, department)`, two per entity.
fn people() -> Vec<(String, String, &'static str)> {
    let mut out = Vec::new();
    for ((entity, ..), teams) in entities() {
        for team in teams {
            let name = format!("Synthetic Person {}", out.len() + 1);
            out.push((name, entity.clone(), team));
        }
    }
    out
}

/// Runs the dry run, answers each of the `entities` questions with its one candidate, and checks
/// that nothing else was asked and everybody employed is in their department at their own head office.
async fn confirm_each_entity(
    i: &Importer,
    run: Uuid,
    places: &[(Uuid, [Uuid; 2])],
    entities: usize,
) -> String {
    let asked = i.dry_run(run, Decisions::default()).await;
    let mut decisions = Decisions::default();
    for item in &asked.review.items {
        let resolution = item.resolution.as_ref();
        assert_eq!(
            (item.reason, resolution.map(|r| r.decision)),
            ("company_unconfirmed", Some("company_map")),
            "{:?}",
            asked.review.items
        );
        assert_eq!(item.candidates.len(), 1, "{item:?}");
        let key = resolution.unwrap().key.clone();
        decisions
            .company_map
            .insert(key, Some(item.candidates[0].id));
    }
    assert_eq!(
        decisions.company_map.len(),
        entities,
        "one answer per entity"
    );
    let placed = i.dry_run(run, decisions).await;
    assert_eq!(placed.review.blocking, 0, "{:?}", placed.review.items);
    let at: Vec<_> = placed
        .rows
        .iter()
        .map(|row| row.new_person.as_ref().unwrap())
        .filter(|person| person.status != "EXITED")
        .map(|person| (person.org_unit_id, person.workplace_id))
        .collect();
    let expected: Vec<_> = places
        .iter()
        .flat_map(|(head, teams)| teams.map(|team| (Some(team), Some(*head))))
        .collect();
    assert_eq!(at, expected);
    placed.dry_run_digest
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_entities_with_a_head_office_of_the_same_name_each_place_their_own_people(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let places = two_entities(&i).await;
    // After go-live each entity is confirmed once; during setup the certified names bind unasked.
    i.operating().await;
    let people = people();
    let numbers: Vec<(String, String)> = (1..=people.len())
        .map(|n| (format!("F-{n}"), synthetic_rrn(&format!("F-{n}"))))
        .collect();
    // The form's own Korean headers, as a roster copied from it carries them.
    let columns = form_columns(true);
    let header = |key: &str| {
        columns
            .iter()
            .find(|c| c.key == key)
            .unwrap()
            .header
            .as_str()
    };
    let keys = [
        "name",
        "rrn",
        "employee_number",
        "hire_date",
        "org_unit",
        "company",
        "workplace",
    ];
    let mut rows = vec![keys.map(header).to_vec()];
    for ((name, entity, team), (number, rrn)) in people.iter().zip(&numbers) {
        rows.push(vec![name, rrn, number, "2024-03-04", team, entity, HEAD]);
    }
    let sheet: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let run = i
        .preview(
            "entities.xlsx",
            &[table("Roster", 0, &sheet)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let digest = confirm_each_entity(&i, run, &places, 2).await;
    i.apply(run, &digest).await.unwrap();
    for (head, _) in &places {
        let sql = format!(
            "SELECT count(*) FROM employment_assignments WHERE org_id = $1 \
             AND workplace_id = '{head}' AND superseded_at IS NULL"
        );
        assert_eq!(i.count(&sql).await, 2, "two people at each head office");
    }
}

/// Every sheet of `bytes` as the importer's grid: each non-empty cell as the text Excel shows.
fn grid_of(bytes: Vec<u8>) -> Vec<GridSheet> {
    let book = reader::xlsx::read_reader(Cursor::new(bytes), true).unwrap();
    book.sheet_collection()
        .iter()
        .map(|sheet| {
            let mut rows: Vec<GridRow> = Vec::new();
            let mut cells: Vec<_> = sheet.collection_to_hashmap().values().collect();
            cells.sort_by_key(|c| (c.coordinate().row_num(), c.coordinate().col_num()));
            for cell in cells.into_iter().filter(|c| !c.value().is_empty()) {
                let (row, col) = (
                    cell.coordinate().row_num() - 1,
                    cell.coordinate().col_num() - 1,
                );
                let value = (col, Cell::Text(cell.value().into_owned()));
                match rows.last_mut() {
                    Some(last) if last.index == row => last.cells.push(value),
                    _ => rows.push(GridRow {
                        index: row,
                        cells: vec![value],
                    }),
                }
            }
            GridSheet {
                hidden_columns: Vec::new(),
                name: sheet.name().to_owned(),
                rows,
            }
        })
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_downloaded_form_filled_in_asks_nothing_during_setup(pool: PgPool) {
    a_downloaded_form_filled_in(pool, false).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_downloaded_form_filled_in_asks_for_each_entity_only_after_go_live(pool: PgPool) {
    a_downloaded_form_filled_in(pool, true).await;
}

/// Four people who work and one who left, by the form's own exit column. Nothing is asked about the
/// date; after go-live (`operating`) each of the two entities is confirmed once.
async fn a_downloaded_form_filled_in(pool: PgPool, operating: bool) {
    const LEFT: (&str, &str) = ("Synthetic Former", "2025-06-30");
    let mut i = importer(pool).await;
    // Uploaded exactly as filled in.
    i.add_identity = false;
    let places = two_entities(&i).await;
    if operating {
        i.operating().await;
    }
    let form =
        i.f.hr
            .employee_import_form(&i.f.principal, true)
            .await
            .unwrap();
    // Both entities, and the workplace name they share once: the row's entity says which one.
    assert_eq!(form.companies, entities().map(|((name, ..), _)| name));
    assert_eq!(form.workplaces, [HEAD]);
    let bytes = write_form(&form).unwrap();
    let mut book = reader::xlsx::read_reader(Cursor::new(bytes), true).unwrap();
    let roster = book.sheet_mut(0).unwrap();
    let at = |key: &str| {
        let column = form.columns.iter().position(|c| c.key == key).unwrap();
        u32::try_from(column + 1).unwrap()
    };
    let (_, entity, team) = people().remove(0);
    let everybody = people().into_iter().chain([(LEFT.0.into(), entity, team)]);
    for (n, (name, entity, team)) in everybody.enumerate() {
        let row = u32::try_from(n).unwrap() + 2;
        // A number with a leading zero stays text, as the form's text column keeps it.
        let (number, rrn) = (format!("0{}", n + 1), synthetic_rrn(&name));
        for (key, value) in [
            ("name", name.as_str()),
            ("rrn", &rrn),
            ("employee_number", &number),
            ("hire_date", "2024-03-04"),
            ("org_unit", team),
            ("company", &entity),
            ("workplace", HEAD),
        ] {
            roster.cell_mut((at(key), row)).set_value_string(value);
        }
        if name == LEFT.0 {
            (roster.cell_mut((at("exit_date"), row))).set_value_string(LEFT.1);
        }
    }
    let mut filled = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut filled).unwrap();
    let preview = i
        .preview_unconfirmed(
            &form.filename,
            &grid_of(filled),
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap();
    assert_eq!(
        (preview.sheets_needing_mapping, preview.candidate_rows),
        (0, 5)
    );
    assert_eq!(preview.sheets.len(), 1, "{:?}", preview.sheets);
    assert_eq!(preview.sheets[0]["status"], "mapped");
    let digest =
        confirm_each_entity(&i, preview.run_id, &places, if operating { 2 } else { 0 }).await;
    i.apply(preview.run_id, &digest).await.unwrap();
    let left: Vec<(String, String)> = sqlx::query_as(
        "SELECT name, exit_date FROM employees WHERE org_id = $1 AND employment_status = 'EXITED'",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert_eq!(left, [(LEFT.0.to_owned(), LEFT.1.to_owned())]);
    let everybody = "SELECT count(*) FROM employees WHERE org_id = $1";
    assert_eq!(i.count(everybody).await, 5);
}

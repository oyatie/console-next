// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two legal entities that each have a workplace named 본사: a roster naming each
//! person's entity places them at their own entity's 본사 once each entity is
//! confirmed, and the standard form, downloaded and filled in, comes back with no
//! mapping question at all. People and numbers are synthetic.

use std::io::Cursor;

use console_hr_adapter_postgres::import::form_book::write_form;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::grid::{Cell, GridRow, GridSheet};
use console_hr_domain::import::plan::Decisions;
use console_platform_excel::umya_spreadsheet::{self, reader};
use sqlx::PgPool;
use uuid::Uuid;

use crate::file_place::{department, entity};
use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{Importer, importer, table};

const HEAD: &str = "본사";
/// `(name, corporate no., business no.)`, as the entity fixture registers one.
type Registered = (&'static str, &'static str, &'static str);
/// Each entity and the two departments of its 본사.
const ENTITIES: [(Registered, [&str; 2]); 2] = [
    (
        ("주식회사 가나", "000211-0006241", "000-81-00009"),
        ["영업팀", "재무팀"],
    ),
    (
        ("주식회사 나라", "000211-0006259", "000-81-00071"),
        ["개발팀", "생산팀"],
    ),
];

/// Each entity's 본사 and its departments.
async fn two_entities(i: &Importer) -> Vec<(Uuid, [Uuid; 2])> {
    let mut out = Vec::new();
    for (registered, teams) in ENTITIES {
        let (head, store) = entity(i, registered, HEAD).await;
        let first = department(i, &store, teams[0], head).await;
        let second = department(i, &store, teams[1], head).await;
        out.push((head, [first, second]));
    }
    out
}

/// Each person: `(name, entity, department)`, two per entity.
fn people() -> Vec<(String, &'static str, &'static str)> {
    let mut out = Vec::new();
    for ((entity, ..), teams) in ENTITIES {
        for team in teams {
            out.push((format!("홍길동{}", out.len() + 1), entity, team));
        }
    }
    out
}

/// Runs the dry run, answers each entity question with its one candidate, and checks
/// that nothing else was asked and every person is in their department at their own 본사.
async fn confirm_each_entity(i: &Importer, run: Uuid, places: &[(Uuid, [Uuid; 2])]) -> String {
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
    assert_eq!(decisions.company_map.len(), 2, "one answer per entity");
    let placed = i.dry_run(run, decisions).await;
    assert_eq!(placed.review.blocking, 0, "{:?}", placed.review.items);
    let at: Vec<_> = placed
        .rows
        .iter()
        .map(|row| {
            let person = row.new_person.as_ref().unwrap();
            (person.org_unit_id, person.workplace_id)
        })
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
    let people = people();
    let numbers: Vec<(String, String)> = (1..=people.len())
        .map(|n| (format!("F-{n}"), synthetic_rrn(&format!("F-{n}"))))
        .collect();
    let mut rows = vec![vec![
        "성명 *",
        "주민등록번호 *",
        "사번",
        "입사일 *",
        "부서",
        "법인",
        "사업장",
    ]];
    for ((name, entity, team), (number, rrn)) in people.iter().zip(&numbers) {
        rows.push(vec![name, rrn, number, "2024-03-04", team, entity, HEAD]);
    }
    let sheet: Vec<&[&str]> = rows.iter().map(Vec::as_slice).collect();
    let run = i
        .preview(
            "entities.xlsx",
            &[table("직원 명부", 0, &sheet)],
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap()
        .run_id;
    let digest = confirm_each_entity(&i, run, &places).await;
    i.apply(run, &digest).await.unwrap();
    for (head, _) in &places {
        let sql = format!(
            "SELECT count(*) FROM employment_assignments WHERE org_id = $1 \
             AND workplace_id = '{head}' AND superseded_at IS NULL"
        );
        assert_eq!(i.count(&sql).await, 2, "two people at each 본사");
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
async fn a_downloaded_form_filled_in_imports_with_no_mapping_question(pool: PgPool) {
    let mut i = importer(pool).await;
    // Uploaded exactly as filled in.
    i.add_identity = false;
    let places = two_entities(&i).await;
    let form =
        i.f.hr
            .employee_import_form(&i.f.principal, true)
            .await
            .unwrap();
    // Both entities, and the workplace name they share once: the entity says which one.
    assert_eq!(form.companies, ENTITIES.map(|((name, ..), _)| name));
    assert_eq!(form.workplaces, [HEAD]);
    let bytes = write_form(&form).unwrap();
    let mut book = reader::xlsx::read_reader(Cursor::new(bytes), true).unwrap();
    let roster = book.sheet_mut(0).unwrap();
    let at = |key: &str| {
        let column = form.columns.iter().position(|c| c.key == key).unwrap();
        u32::try_from(column + 1).unwrap()
    };
    for (n, (name, entity, team)) in people().into_iter().enumerate() {
        let row = u32::try_from(n).unwrap() + 2;
        // A number with a leading zero stays text, as the form's text column keeps it.
        let (number, rrn) = (format!("0{}", n + 1), synthetic_rrn(&name));
        for (key, value) in [
            ("name", name.as_str()),
            ("rrn", &rrn),
            ("employee_number", &number),
            ("hire_date", "2024-03-04"),
            ("org_unit", team),
            ("company", entity),
            ("workplace", HEAD),
        ] {
            roster.cell_mut((at(key), row)).set_value_string(value);
        }
    }
    let mut filled = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut filled).unwrap();
    let preview = i
        .preview_unconfirmed(
            "직원_가져오기_양식.xlsx",
            &grid_of(filled),
            &WorkbookMappingRequest::default(),
        )
        .await
        .unwrap();
    assert_eq!(
        (preview.sheets_needing_mapping, preview.candidate_rows),
        (0, 4)
    );
    assert_eq!(preview.sheets.len(), 1, "{:?}", preview.sheets);
    assert_eq!(preview.sheets[0]["status"], "mapped");
    let digest = confirm_each_entity(&i, preview.run_id, &places).await;
    let report = i.apply(preview.run_id, &digest).await.unwrap();
    assert_eq!(
        i.count("SELECT count(*) FROM employees WHERE org_id = $1")
            .await,
        4,
        "{report:?}"
    );
}

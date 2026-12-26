// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the workplace and department texts of a second upload mean for people already recorded:
//! the place that bears the name today, else the one answered once or called so before.

use console_entity_adapter_postgres::PgEntityStore;
use console_entity_application::{OrgSetupOp, Revision};
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::grid::GridSheet;
use console_hr_domain::import::names::answer_key;
use console_hr_domain::import::plan::{Decisions, ImportRow, PlannedRow};
use sqlx::PgPool;
use uuid::Uuid;

use crate::entity_fixture;
use crate::file_place::{ENTITY, actor, department, entity};
use crate::harness::{Importer, decisions, importer, table};
use crate::setup_removal_holds::sibling;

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
    // A row with no registration number names no company at all.
    let company = |person: &[&str; 5]| if person[2].is_empty() { "" } else { ENTITY };
    let rows: Vec<Vec<&str>> = (people.iter())
        .map(|person| [&person[..], &[company(person), "2024-03-04"]].concat())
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
    let named = !person[2].is_empty();
    let row = ImportRow {
        company: if named { ENTITY.into() } else { String::new() },
        company_brn: named.then(|| person[2].into()),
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
    // Before go-live the new person's workplace and department are registered under the texts,
    // which mean them now.
    let (known, new) = again(&i, &[ONE, OTHER, NEW], decisions()).await;
    let both = [vec![FORCED.to_owned(), TOWERED.to_owned()], vec![]];
    assert_eq!(known, both);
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

/// A place renamed since the file was written is still where its people are: nobody is listed as
/// moved, until another place has the name. The company of the same name keeps its own.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_place_renamed_since_the_last_file_moves_nobody(pool: PgPool) {
    let i = importer(pool).await;
    let (store, [(office, sales), _]) = placed_by_hand(&i).await;
    let at = |mut person: [&'static str; 5]| {
        (person[3], person[4]) = ("Head Office", "Sales");
        person
    };
    let people = [at(ONE), at(OTHER)];
    let named = async || again(&i, &people, decisions()).await.0;
    let nothing: [Vec<String>; 2] = [vec![], vec![]];
    assert_eq!(named().await, nothing);
    let mut input = entity_fixture::workplace_from(Uuid::nil(), "Headquarters").input;
    (input.registration_id, input.status) = (None, Some("CONTINUING".into()));
    let revision = Revision {
        expected_version: Some(1),
        effective_from: Some("2026-01-01".into()),
        reason_code: Some("RENAME".into()),
        input,
    };
    let cmd = || entity_fixture::cmd(&actor(&i));
    (store.revise_workplace(&cmd(), office, revision, entity_fixture::port()))
        .await
        .unwrap();
    let rename = OrgSetupOp::Rename {
        org_unit_id: Some(sales),
        expected_version: Some(1),
        name: Some("Sales Team".into()),
    };
    (store.apply_org_setup_batch(&cmd(), vec![rename], entity_fixture::port()))
        .await
        .unwrap();
    assert_eq!(named().await, nothing);
    sibling(&i, office, "Head Office").await;
    department(&i, &store, "Sales", office).await;
    let moved = [
        "org_unit: Sales Team -> Sales".to_owned(),
        "workplace: Headquarters -> Head Office".to_owned(),
    ];
    for live in [false, true] {
        if live {
            i.operating().await;
        }
        assert_eq!(named().await, [moved.to_vec(), vec![]], "live: {live}");
    }
}

/// A client with one company leaves its column empty, as the guide says: what the texts were
/// answered with once counts there too, until a place has the name.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_answer_is_not_recalled_once_a_place_has_the_name(pool: PgPool) {
    let i = importer(pool).await;
    let alone = |mut person: [&'static str; 5]| {
        person[2] = "";
        person
    };
    let (one, new) = (alone(ONE), alone(NEW));
    let (office, store) = entity(&i, (ENTITY, "000211-0006241", ONE[2]), "Head Office").await;
    let sales = department(&i, &store, "Sales", office).await;
    let mut answers = decisions();
    answered(&mut answers, one, (Some(office), Some(sales)));
    i.load("first.xlsx", &[placed(&[one])], answers).await;
    // Before go-live the new person's department is registered under its text, which means it now.
    let read = again(&i, &[one, new], decisions()).await;
    assert_eq!(read, (vec![vec![FORCED.to_owned()]], Some(office)));
    let nothing: [Vec<String>; 1] = [vec![]];
    let tower = sibling(&i, office, TOWER).await;
    let force = department(&i, &store, FORCE, tower).await;
    let moved = [vec![FORCED.to_owned(), TOWERED.to_owned()]];
    for live in [false, true] {
        if live {
            i.operating().await;
        }
        let read = again(&i, &[one, new], decisions()).await;
        assert_eq!(read, (moved.to_vec(), Some(tower)), "live: {live}");
        // This run's answer goes before the name.
        let mut answers = decisions();
        answered(&mut answers, one, (Some(office), Some(sales)));
        let read = again(&i, &[one, new], answers).await;
        assert_eq!(read, (nothing.to_vec(), Some(office)), "live: {live}");
    }
    // Two places of one name: what was answered says which, as long as it is one of them.
    let mut answers = decisions();
    answered(&mut answers, one, (Some(tower), Some(force)));
    i.load("third.xlsx", &[placed(&[new])], answers).await;
    sibling(&i, office, TOWER).await;
    let next = ["Synthetic Next", "S-4", "", TOWER, FORCE];
    assert_eq!(again(&i, &[next], decisions()).await.1, Some(tower));
}

/// Two companies have a head office, and the file names no company. Whoever is at one of them is
/// where it says, whichever a new person's text was answered to mean; a place only the other
/// company has is listed under it; and a text left unplaced once is not asked about again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn places_of_one_name_in_two_companies_are_told_apart(pool: PgPool) {
    const HEAD: &str = "Head Office";
    let i = importer(pool).await;
    let other = [ENTITY, ENTITY.rsplit(' ').next().unwrap()].concat();
    entity(&i, (ENTITY, "000211-0006241", ONE[2]), HEAD).await;
    let (there, _) = entity(&i, (&other, "000211-0006259", OTHER[2]), HEAD).await;
    sibling(&i, there, "Plant").await;
    let at = |person: [&'static str; 5], brn, place| [person[0], person[1], brn, place, ""];
    let first = placed(&[at(ONE, ONE[2], HEAD)]);
    i.load("first.xlsx", &[first], decisions()).await;
    i.operating().await;
    let means = |to: Option<Uuid>| {
        let mut answers = decisions();
        (answers.workplace_map).insert(HEAD.into(), to);
        answers
    };
    let (one, new) = (at(ONE, "", HEAD), at(NEW, "", HEAD));
    let read = again(&i, &[one, new], means(Some(there))).await;
    assert_eq!(read, (vec![vec![]], Some(there)));
    let (moved, _) = again(&i, &[at(ONE, "", "Plant")], decisions()).await;
    let line = format!("workplace: {ENTITY} > {HEAD} -> {other} > Plant");
    assert_eq!(moved, [[line]]);
    (i.load("second.xlsx", &[placed(&[new])], means(None))).await;
    let next = placed(&[["Synthetic Next", "S-4", "", HEAD, ""]]);
    let run = (i.preview("third.xlsx", &[next], &WorkbookMappingRequest::default()))
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    let asked: Vec<_> = plan.review.items.iter().map(|item| item.reason).collect();
    assert!(!asked.contains(&"workplace_unmapped"), "{asked:?}");
}

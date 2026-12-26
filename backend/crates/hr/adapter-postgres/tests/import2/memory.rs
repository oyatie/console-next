//! What the operator mapped once — a header label, an employment status text —
//! is offered again on the next file.

use console_hr_domain::import::detect::{SheetMappingRequest, WorkbookMappingRequest, memory_key};
use console_hr_domain::import::exit_day::ExitDay;
use console_hr_domain::import::fields::EMPLOYEE_IMPORT_FIELD_DEFINITIONS;
use console_hr_domain::import::grid::GridSheet;
use sqlx::PgPool;

use crate::harness::synthetic_identity::{HEADER, synthetic_rrn};
use crate::harness::{decisions, importer, map, table};

#[path = "place_model.rs"]
mod place_model;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn mapped_labels_and_values_are_remembered_per_tenant(pool: PgPool) {
    let i = importer(pool).await;
    // The person column's header is no label the catalog reads, so the fixture's number column is written out here.
    let rrn = synthetic_rrn("memory");
    let file = || {
        vec![table(
            "인원",
            0,
            &[
                &["직원", "입사일", "재직상태", HEADER],
                &["가나", "2024-01-02", "파견", &rrn],
            ],
        )]
    };
    let mapping = WorkbookMappingRequest {
        sheets: map(&[(
            "인원",
            SheetMappingRequest {
                two_digit_year_base: None,
                exit_day: Default::default(),
                header_row: Some(1),
                columns: map(&[("A", Some("name".to_owned()))]),
                skip: Some(false),
            },
        )]),
    };
    let run = i.preview("a.xlsx", &file(), &mapping).await.unwrap().run_id;
    let plan = i.dry_run(run, decisions()).await;
    let status = plan
        .review
        .items
        .iter()
        .find(|item| item.reason == "status_unmapped")
        .unwrap();
    assert_eq!(status.resolution.as_ref().unwrap().decision, "status_map");
    let mut answer = decisions();
    answer.status_map = map(&[("파견", "ACTIVE".to_owned())]);
    let plan = i.dry_run(run, answer).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();

    let again = i
        .preview_unconfirmed("b.xlsx", &file(), &Default::default())
        .await
        .unwrap();
    assert_eq!(again.sheets[0]["status"], "needs_mapping");
    assert_eq!(again.sheets[0]["needs_confirmation"], true);
    assert_eq!(again.sheets[0]["columns"][0]["source"], "remembered");
    let confirmed = i
        .preview("b.xlsx", &file(), &Default::default())
        .await
        .unwrap();
    let plan = i.dry_run(confirmed.run_id, decisions()).await;
    assert!(
        plan.remembered
            .iter()
            .any(|r| r.decision == "status_map" && r.key == "파견")
    );
    assert!(plan.rows.iter().all(|r| r.refusal_code.is_none()));
}

const COLUMNS: &str = "SELECT count(*) FROM import_column_memory WHERE org_id = $1";
const VALUES: &str = "SELECT count(*) FROM import_value_memory WHERE org_id = $1";

/// One person; the operator swaps the job and position columns, labelled by catalog synonyms (an
/// exact field name is read before memory, a synonym after it).
fn swapped_file() -> (Vec<GridSheet>, WorkbookMappingRequest) {
    let rrn = synthetic_rrn("forget");
    let sheets = vec![table(
        "People",
        0,
        &[
            &[
                "name",
                "hire_date",
                "work_type",
                "title",
                "employment_status",
                HEADER,
            ],
            &[
                "Synthetic Person",
                "2024-01-02",
                "Sales",
                "Manager",
                "Seconded",
                &rrn,
            ],
        ],
    )];
    let swap = map(&[
        ("C", Some("position".to_owned())),
        ("D", Some("job".to_owned())),
    ]);
    (sheets, sheet_mapping("People", swap))
}

fn sheet_mapping(
    sheet: &str,
    columns: std::collections::BTreeMap<String, Option<String>>,
) -> WorkbookMappingRequest {
    WorkbookMappingRequest {
        sheets: map(&[(
            sheet,
            SheetMappingRequest {
                two_digit_year_base: None,
                exit_day: Default::default(),
                header_row: Some(1),
                columns,
                skip: Some(false),
            },
        )]),
    }
}

/// Applies the swapped file with its status text answered, and returns the run.
async fn apply_swapped(i: &crate::harness::Importer) -> uuid::Uuid {
    let (file, swap) = swapped_file();
    let run = i.preview("a.xlsx", &file, &swap).await.unwrap().run_id;
    let mut answer = decisions();
    answer.status_map = map(&[("Seconded", "ACTIVE".to_owned())]);
    let plan = i.dry_run(run, answer).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(i.count(VALUES).await, 1, "the status answer is remembered");
    run
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_rolled_back_run_forgets_what_it_mapped(pool: PgPool) {
    let i = importer(pool).await;
    let run = apply_swapped(&i).await;
    let (file, _) = swapped_file();
    let read = |sheets: &[serde_json::Value]| {
        let column = |n: usize| {
            let c = &sheets[0]["columns"][n];
            (
                c["target"].as_str().map(str::to_owned),
                c["source"].as_str().map(str::to_owned),
            )
        };
        [column(2), column(3)]
    };
    let pair = |target: &str, source: &str| (Some(target.to_owned()), Some(source.to_owned()));
    let before = (i
        .preview_unconfirmed("b.xlsx", &file, &Default::default())
        .await)
        .unwrap();
    assert_eq!(
        read(&before.sheets),
        [pair("position", "remembered"), pair("job", "remembered")]
    );
    crate::setup_org::roll_back(&i, run).await;
    assert_eq!((i.count(COLUMNS).await, i.count(VALUES).await), (0, 0));
    // The same file again is read from the catalog, not from the swap, and its status is asked.
    let again = (i
        .preview_unconfirmed("c.xlsx", &file, &Default::default())
        .await)
        .unwrap();
    assert_eq!(
        read(&again.sheets),
        [pair("job", "catalog"), pair("position", "catalog")]
    );
    let confirmed = i
        .preview("b.xlsx", &file, &Default::default())
        .await
        .unwrap();
    let plan = i.dry_run(confirmed.run_id, decisions()).await;
    assert!(plan.remembered.is_empty(), "{:?}", plan.remembered);
    assert!(
        plan.review
            .items
            .iter()
            .any(|item| item.reason == "status_unmapped")
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_label_a_later_file_mapped_again_stays_after_the_rollback(pool: PgPool) {
    let i = importer(pool).await;
    let run = apply_swapped(&i).await;
    // A later file, previewed only, maps its position column to the job again.
    let rrn = synthetic_rrn("later");
    let later = [table(
        "Later",
        0,
        &[
            &["name", "title", HEADER],
            &["Synthetic Later", "Manager", &rrn],
        ],
    )];
    let swap = sheet_mapping("Later", map(&[("B", Some("job".to_owned()))]));
    i.preview("c.xlsx", &later, &swap).await.unwrap();
    crate::setup_org::roll_back(&i, run).await;
    let kept: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT header_key, target FROM import_column_memory WHERE org_id = $1 ORDER BY header_key",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert!(
        kept.contains(&(memory_key("title"), Some("job".into()))),
        "{kept:?}"
    );
    assert!(
        !kept.iter().any(|(key, _)| *key == memory_key("work_type")),
        "{kept:?}"
    );
    assert!(
        !kept.iter().any(|(key, _)| *key == memory_key("hire_date")),
        "{kept:?}"
    );
}

/// What an exit column holds is answered for one file: the last working day is recorded, and the
/// next file with the heading is asked again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn what_an_exit_column_holds_is_asked_in_every_file(pool: PgPool) {
    let i = importer(pool).await;
    let rrn = synthetic_rrn("left");
    let header = ["name", "hire_date", "Left on", HEADER];
    let person = ["Synthetic Left", "2024-01-02", "2026-03-01", &rrn];
    let file = [table("People", 0, &[&header, &person])];
    let mut mapping = sheet_mapping("People", map(&[("C", Some("exit_date".to_owned()))]));
    mapping.sheets.get_mut("People").unwrap().exit_day = map(&[("C", ExitDay::DayAfter)]);
    let run = i.preview("a.xlsx", &file, &mapping).await.unwrap().run_id;
    let plan = i.dry_run(run, decisions()).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let left: String = sqlx::query_scalar("SELECT exit_date FROM employees WHERE org_id = $1")
        .bind(i.org())
        .fetch_one(&i.owner)
        .await
        .unwrap();
    assert_eq!(left, "2026-02-28");
    let unanswered = WorkbookMappingRequest::default();
    let next = i.preview_unconfirmed("b.xlsx", &file, &unanswered).await;
    let column = &next.unwrap().sheets[0]["exit_columns"][0];
    assert_eq!(column["day"], serde_json::Value::Null);
    assert_eq!(column["asked"]["day_before"], "2026-02-28");
}

/// Reads a file with `headings` beside the person, confirmed as `answers` where they are given: the
/// field of each heading, and whether every column counts as saved, which the one click asks for.
async fn read_headings(
    i: &crate::harness::Importer,
    headings: &[&str],
    answers: Option<&[Option<&str>]>,
) -> (Vec<Option<String>>, bool) {
    let rrn = synthetic_rrn("headings");
    let head = [&[HEADER, "name"][..], headings].concat();
    let row = [
        &[&*rrn, "Synthetic"][..],
        &vec!["Synthetic"; headings.len()],
    ]
    .concat();
    let mapping = answers.map(|answers| {
        let all = [&[Some("rrn"), Some("name")][..], answers].concat();
        let columns = ["A", "B", "C", "D"].iter().zip(all);
        let columns = columns.map(|(at, to)| ((*at).to_owned(), to.map(str::to_owned)));
        sheet_mapping("People", columns.collect())
    });
    let mapping = mapping.unwrap_or_default();
    let file = [table("People", 0, &[&head, &row])];
    let read = i.preview_unconfirmed("a.xlsx", &file, &mapping).await;
    let sheets = read.unwrap().sheets;
    let columns = sheets[0]["columns"].as_array().unwrap();
    let field = |c: &serde_json::Value| c["target"].as_str().map(str::to_owned);
    let saved = columns.iter().all(|c| c["source"] == "remembered");
    (columns[2..].iter().map(field).collect(), saved)
}

/// A heading that stands twice is remembered with its field, not with the column that was left out
/// because the field was taken. What a person left out in every column with the heading stays out.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_heading_that_stands_twice_is_remembered_with_its_field(pool: PgPool) {
    let i = importer(pool).await;
    let mut fields = EMPLOYEE_IMPORT_FIELD_DEFINITIONS.iter();
    let phone = fields.find(|f| f.target == "phone").unwrap();
    let field = || Some("phone".to_owned());
    // The field's own key, and a heading of the catalogue.
    for heading in [phone.target, phone.aliases[2]] {
        let (one, two) = ([heading], [heading; 2]);
        read_headings(&i, &one, Some(&[Some("phone")])).await;
        // The second one finds its field taken. The sheet is confirmed as it was read.
        let read = read_headings(&i, &two, None).await;
        assert_eq!(read, (vec![field(), None], false), "{heading}");
        read_headings(&i, &two, Some(&[Some("phone"), None])).await;
        let read = read_headings(&i, &one, None).await;
        assert_eq!(read, (vec![field()], true), "{heading}");
        // Left out by a person: in the only column with it, then in both.
        read_headings(&i, &one, Some(&[None])).await;
        let read = read_headings(&i, &one, None).await;
        assert_eq!(read, (vec![None], true), "{heading}");
        read_headings(&i, &one, Some(&[Some("phone")])).await;
        read_headings(&i, &two, Some(&[None, None])).await;
        let read = read_headings(&i, &two, None).await;
        assert_eq!(read, (vec![None, None], true), "{heading}");
    }
}

/// The memory knows a heading, not which of two columns with it: no such sheet counts as saved, so
/// a person looks at its columns. Two headings that were each saved do.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_columns_of_one_heading_are_no_saved_choice(pool: PgPool) {
    let i = importer(pool).await;
    for (heading, answers) in [
        ("mobile", [None, Some("phone")]),
        ("title", [Some("job"), Some("position")]),
    ] {
        read_headings(&i, &[heading; 2], Some(&answers)).await;
        let (_, saved) = read_headings(&i, &[heading; 2], None).await;
        assert!(!saved, "{heading}");
    }
    let read = read_headings(&i, &["mobile", "title"], None).await;
    let fields = ["phone", "position"].map(|field| Some(field.to_owned()));
    assert_eq!(read, (fields.to_vec(), true));
}

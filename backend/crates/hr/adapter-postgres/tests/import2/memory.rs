//! What the operator mapped once — a header label, an employment status text —
//! is offered again on the next file.

use console_hr_domain::import::detect::{SheetMappingRequest, WorkbookMappingRequest, memory_key};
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
    // A person here confirmed this sheet, the registration number's label included: it is read at once.
    assert_eq!(again.sheets[0]["status"], "mapped");
    assert!(again.sheets[0]["needs_confirmation"].is_null());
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_confirmed_sheet_is_read_again_at_once_and_its_mapping_reads_no_other_sheet(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let rrn = synthetic_rrn("second sheet");
    let layout = |name: &str| {
        table(
            name,
            0,
            &[
                &["name", "hire_date", HEADER],
                &["Synthetic Person", "2024-01-02", &rrn],
            ],
        )
    };
    // A person confirms the sheet on the first file.
    i.preview("a.xlsx", &[layout("People")], &Default::default())
        .await
        .unwrap();
    let again = (i
        .preview_unconfirmed(
            "b.xlsx",
            &[layout("People"), layout("Others")],
            &Default::default(),
        )
        .await)
        .unwrap();
    assert_eq!(again.sheets[0]["status"], "mapped", "{}", again.sheets[0]);
    assert_eq!(again.sheets[1]["status"], "needs_mapping");
    assert_eq!(again.sheets[1]["needs_confirmation"], true);
    assert_eq!(again.sheets[1]["columns"][2]["source"], "remembered");
    assert_eq!(
        (again.sheets_needing_mapping, again.sealed_identities),
        (1, 1)
    );
    assert_eq!(again.input_rows, 1);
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

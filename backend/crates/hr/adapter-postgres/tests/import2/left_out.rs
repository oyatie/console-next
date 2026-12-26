// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a file holds that is not imported is named before the import and in its receipt alike.

use console_hr_domain::import::detect::{WorkbookMappingRequest, memory_key};
use console_hr_domain::import::fields::EMPLOYEE_IMPORT_FIELD_DEFINITIONS;
use serde_json::{Value, json};
use sqlx::PgPool;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{decisions, importer, table};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_column_left_out_is_named_in_the_receipt_and_in_the_next_preview(pool: PgPool) {
    let i = importer(pool).await;
    let number = synthetic_rrn("left out");
    let file = [
        table(
            "Staff",
            0,
            &[
                &["name", "rrn", "Mobile", "Locker", "Remark"],
                &["Synthetic One", &number, "01012345678", "B-117", ""],
            ],
        ),
        table("Notes", 0, &[&["name"], &["Synthetic Two"]]),
    ];
    let mapping = |staff: Value| -> WorkbookMappingRequest {
        serde_json::from_value(json!({ "sheets": { "Staff": staff, "Notes": { "skip": true } } }))
            .unwrap()
    };
    let columns = json!({ "A": "name", "B": "rrn", "C": null, "D": null, "E": null });
    let confirmed = mapping(json!({ "header_row": 1, "columns": columns }));
    let read = i.preview("a.xlsx", &file, &confirmed).await.unwrap();
    let plan = i.dry_run(read.run_id, decisions()).await;
    i.apply(read.run_id, &plan.dry_run_digest).await.unwrap();

    let caller = || i.f.principal.clone();
    let left = json!([
        { "column": "C", "heading": "Mobile" }, { "column": "D", "heading": "Locker" }
    ]);
    let receipt = i.f.hr.import_run(caller(), read.run_id).await.unwrap();
    assert_eq!(
        receipt.sheets.unwrap(),
        json!([
            { "name": "Staff", "status": "mapped", "left_out": left },
            { "name": "Notes", "status": "skipped" }
        ])
    );
    let listed = i.f.hr.import_runs(caller(), Default::default()).await;
    assert!(listed.unwrap().items[0].sheets.is_none());

    // The next file waits for one click, told that nothing brings the phone; taken, it is still not confirmed.
    let unasked = WorkbookMappingRequest::default();
    let next = i.preview_unconfirmed("b.xlsx", &file, &unasked).await;
    let staff = next.unwrap().sheets.remove(0);
    assert_eq!(staff["needs_confirmation"], true);
    let mut known = left.clone();
    known[0]["catalogue_target"] = "phone".into();
    assert_eq!(staff["left_out"], known);
    let taken = mapping(json!({ "header_row": 1, "columns": { "C": "phone" } }));
    let taken = i.preview_unconfirmed("b.xlsx", &file, &taken).await;
    let staff = taken.unwrap().sheets.remove(0);
    assert_eq!(staff["needs_confirmation"], true);
    assert_eq!(staff["left_out"], json!([left[1]]));
}

/// Days and hours wait for a pay period, which is asked once their sheet is confirmed as it was
/// read: the click keeps them, and what is remembered of them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hours_confirmed_without_a_pay_period_are_read_once_there_is_one(pool: PgPool) {
    let i = importer(pool).await;
    let number = synthetic_rrn("hours");
    let overtime =
        (EMPLOYEE_IMPORT_FIELD_DEFINITIONS.iter()).find(|f| f.target == "overtime_hours");
    let heading = &*overtime.unwrap().aliases[0];
    let file = [table(
        "Staff",
        0,
        &[
            &["name", "rrn", heading],
            &["Synthetic One", &number, "8.5"],
        ],
    )];
    let october = Some((
        time::macros::date!(2026 - 10 - 01),
        time::macros::date!(2026 - 10 - 31),
    ));
    let i = &i;
    let file = &file;
    let read = |mapping: Value, period| async move {
        let mapping: WorkbookMappingRequest = serde_json::from_value(mapping).unwrap();
        (i.preview_unconfirmed_for("hours.xlsx", file, &mapping, period)
            .await)
            .unwrap()
    };
    // What the page sends for a sheet left as it stands.
    let as_read = |staff: &Value| {
        let columns: serde_json::Map<_, _> = (staff["columns"].as_array().unwrap().iter())
            .map(|c| (c["column"].as_str().unwrap().into(), c["target"].clone()))
            .collect();
        json!({ "sheets": { "Staff": { "header_row": staff["header_row"], "columns": columns } } })
    };
    let asks_period = |notes: &Value| {
        let notes = notes["notes"].as_array().unwrap();
        notes.iter().any(|n| n["reason"] == "work_period_missing")
    };
    let hours = |run: uuid::Uuid| async move {
        let typed: Option<String> = sqlx::query_scalar(
            "SELECT canonical_row->'canonical'->>'overtime_hours' FROM data_import_rows WHERE run_id = $1",
        )
        .bind(run)
        .fetch_one(&i.owner)
        .await
        .unwrap();
        typed
    };
    let remembered = || async {
        let memory = i.f.hr.import_column_memory(i.f.principal.org_id).await;
        memory.unwrap().get(&memory_key(heading)).cloned()
    };
    let left_out = |run: uuid::Uuid| async move {
        let run = i.f.hr.import_run(i.f.principal.clone(), run).await.unwrap();
        run.sheets.unwrap()[0]["left_out"].clone()
    };
    let known =
        json!([{ "column": "C", "heading": heading, "catalogue_target": "overtime_hours" }]);

    // By the catalogue alone, then as the file before it taught.
    for source in ["catalog", "remembered"] {
        let first = read(json!({}), None).await.sheets.remove(0);
        assert_eq!(first["needs_confirmation"], true);
        assert_eq!(first["columns"][2]["source"], source);
        assert_eq!(first["columns"][2]["target"], "overtime_hours");
        let clicked = read(as_read(&first), None).await;
        assert!(asks_period(&clicked.mapping_profile), "{source}");
        assert_eq!(hours(clicked.run_id).await, None);
        assert_eq!(left_out(clicked.run_id).await[0]["heading"], heading);
        assert_eq!(remembered().await, Some(Some("overtime_hours".into())));
        // Mapped again before the period is chosen, and then read with it.
        let again = read(as_read(&clicked.sheets[0]), None).await;
        assert!(asks_period(&again.mapping_profile), "{source}");
        let dated = read(as_read(&again.sheets[0]), october).await;
        assert!(!asks_period(&dated.mapping_profile));
        assert_eq!(hours(dated.run_id).await.as_deref(), Some("8.500000"));
        assert_eq!(left_out(dated.run_id).await, Value::Null);
    }

    // Remembered as left out, by such a click or on purpose: named with its field, and taken again.
    let mut dropped = as_read(&read(json!({}), None).await.sheets[0]);
    dropped["sheets"]["Staff"]["columns"]["C"] = Value::Null;
    read(dropped, None).await;
    assert_eq!(remembered().await, Some(None));
    let mut next = read(json!({}), None).await.sheets.remove(0);
    assert_eq!(next["left_out"], known);
    next["columns"][2]["target"] = known[0]["catalogue_target"].clone();
    let taken = read(as_read(&next), None).await;
    assert!(asks_period(&taken.mapping_profile));
    assert_eq!(remembered().await, Some(Some("overtime_hours".into())));
}

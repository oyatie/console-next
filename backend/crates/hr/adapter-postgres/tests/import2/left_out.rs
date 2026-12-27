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

/// Days and hours are read for a pay period only, which this upload does not have: they are named
/// among what is left out, with nothing to press, and the click teaches the memory nothing new.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hours_without_a_pay_period_are_named_as_left_out_and_nothing_is_learned(pool: PgPool) {
    let i = importer(pool).await;
    let number = synthetic_rrn("hours");
    let overtime = (EMPLOYEE_IMPORT_FIELD_DEFINITIONS.iter())
        .find(|f| f.target == "overtime_hours")
        .unwrap()
        .aliases[0];
    let days = "Days this month";
    let file = [table(
        "Staff",
        0,
        &[
            &["name", "rrn", overtime, days, "Mobile"],
            &["Synthetic One", &number, "8.5", "21", "010-1234-5678"],
        ],
    )];
    let i = &i;
    let file = &file;
    let read = |mapping: Value, period| async move {
        let mapping: WorkbookMappingRequest = serde_json::from_value(mapping).unwrap();
        (i.preview_unconfirmed_for("hours.xlsx", file, &mapping, period)
            .await)
            .unwrap()
    };
    let columns = |targets: [Value; 5]| {
        let columns: serde_json::Map<_, _> = ["A", "B", "C", "D", "E"]
            .into_iter()
            .map(String::from)
            .zip(targets)
            .collect();
        json!({ "sheets": { "Staff": { "header_row": 1, "columns": columns } } })
    };
    // What the page sends for a sheet left as it stands.
    let as_read = |staff: &Value| {
        columns(std::array::from_fn(|c| {
            staff["columns"][c]["target"].clone()
        }))
    };
    let remembered = |heading: &'static str| async move {
        let memory = i.f.hr.import_column_memory(i.f.principal.org_id).await;
        memory.unwrap().get(&memory_key(heading)).cloned()
    };
    let october = Some((
        time::macros::date!(2026 - 10 - 01),
        time::macros::date!(2026 - 10 - 31),
    ));

    // The company's own heading was read as days once, for a period; the other is new.
    let own = columns([
        json!("name"),
        json!("rrn"),
        Value::Null,
        json!("work_days"),
        Value::Null,
    ]);
    let mut dated = own.clone();
    dated["sheets"]["Staff"]["columns"]["C"] = json!("overtime_hours");
    let dated = read(dated, october).await;
    assert!(dated.available_targets.contains(&"overtime_hours"));
    assert_eq!(remembered(days).await, Some(Some("work_days".into())));
    sqlx::query("DELETE FROM import_column_memory WHERE header_key = $1")
        .bind(memory_key(overtime))
        .execute(&i.owner)
        .await
        .unwrap();

    let named = json!([
        { "column": "C", "heading": overtime },
        { "column": "D", "heading": days },
        { "column": "E", "heading": "Mobile", "catalogue_target": "phone" }
    ]);
    for source in ["catalog", "remembered"] {
        let first = read(json!({}), None).await;
        assert!(!first.available_targets.contains(&"overtime_hours"));
        let staff = &first.sheets[0];
        assert_eq!(staff["needs_confirmation"], true);
        assert_eq!(staff["left_out"], named, "{source}");
        assert_eq!(staff["columns"][2]["source"], source);
        let clicked = read(as_read(staff), None).await;
        assert_eq!(clicked.sheets[0]["left_out"], named, "{source}");
        // What the headings were read as stays, so the next file counts as saved.
        assert_eq!(
            remembered(overtime).await,
            Some(Some("overtime_hours".into()))
        );
        assert_eq!(remembered(days).await, Some(Some("work_days".into())));
        assert_eq!(remembered("Mobile").await, Some(None));
        let run =
            i.f.hr
                .import_run(i.f.principal.clone(), clicked.run_id)
                .await;
        let receipt = run.unwrap().sheets.unwrap()[0]["left_out"].clone();
        let headings = |left: &Value| -> Vec<Value> {
            (left
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["heading"].clone()))
            .collect()
        };
        assert_eq!(headings(&receipt), headings(&named));
    }

    // One left out on purpose, for a period, stays left out.
    read(own, october).await;
    assert_eq!(remembered(overtime).await, Some(None));
    let staff = read(json!({}), None).await.sheets.remove(0);
    assert_eq!(staff["left_out"], named);
    read(as_read(&staff), None).await;
    assert_eq!(remembered(overtime).await, Some(None));
}

/// A field that somebody chose for a heading of days or hours is remembered, wherever the heading
/// stands a second time and is left out: in a sheet before or after, or in the same one.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_field_chosen_for_an_hours_heading_outlives_the_sheets_that_leave_it_out(pool: PgPool) {
    let i = importer(pool).await;
    let number = synthetic_rrn("hours");
    let overtime = (EMPLOYEE_IMPORT_FIELD_DEFINITIONS.iter())
        .find(|f| f.target == "overtime_hours")
        .unwrap()
        .aliases[0];
    let once: [&[&str]; 2] = [&["name", "rrn", overtime], &["Synthetic", &number, "3"]];
    let twice: [&[&str]; 2] = [
        &["name", "rrn", overtime, overtime],
        &["Synthetic", &number, "3", "3"],
    ];
    let file = [
        table("Jan", 0, &once),
        table("Feb", 0, &once),
        table("Mar", 0, &twice),
    ];
    // Left out everywhere, the heading keeps what it is read as.
    let cases = [
        ("", "", "overtime_hours"),
        ("Jan", "C", "position"),
        ("Feb", "C", "position"),
        ("Mar", "C", "position"),
        ("Mar", "D", "position"),
    ];
    for (sheet, column, kept) in cases {
        let mut asked = json!({ "sheets": {} });
        for name in ["Jan", "Feb", "Mar"] {
            asked["sheets"][name] =
                json!({ "header_row": 1, "columns": { "A": "name", "B": "rrn", "C": null } });
        }
        asked["sheets"]["Mar"]["columns"]["D"] = Value::Null;
        if !sheet.is_empty() {
            asked["sheets"][sheet]["columns"][column] = json!("position");
        }
        let mapping: WorkbookMappingRequest = serde_json::from_value(asked).unwrap();
        i.preview_unconfirmed_for("months.xlsx", &file, &mapping, None)
            .await
            .unwrap();
        let target: Option<String> = sqlx::query_scalar(
            "UPDATE import_column_memory now SET target = 'overtime_hours' FROM import_column_memory was
             WHERE now.header_key = $1 AND (was.org_id, was.header_key) = (now.org_id, now.header_key)
             RETURNING was.target",
        )
        .bind(memory_key(overtime))
        .fetch_one(&i.owner)
        .await
        .unwrap();
        assert_eq!(target.as_deref(), Some(kept), "{sheet} {column}");
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a file holds that is not imported is named before the import and in its receipt alike.

use console_hr_domain::import::detect::WorkbookMappingRequest;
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

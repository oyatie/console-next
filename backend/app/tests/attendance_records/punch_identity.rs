// SPDX-License-Identifier: LicenseRef-Proprietary
//! A punch file names a person by id, by employee number and by name: a row whose details belong
//! to different people is held and says why, and nothing is recorded for either of them.

use base64::{Engine as _, engine::general_purpose::STANDARD};
use console_app::{AppState, DatabaseDependency, build_router};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use super::support::{self, Ctx, employee_body, structure, tenant};

const IMPORT: &str = "/api/v1/attendance/batches/import";

/// An administrator where the punch import is released.
async fn administrator(pool: &PgPool) -> Ctx {
    let (org, owner) = tenant(pool, &["SUPER_ADMIN"]).await;
    let mut admin = support::ctx(pool, org, owner, &["SUPER_ADMIN"], None).await;
    let keys = support::keys();
    admin.token = support::token(pool, &keys, org, owner, &["SUPER_ADMIN"]).await;
    let released = [(
        "CONSOLE_RELEASE_TOGGLES",
        "attendance-punch-import".to_owned(),
    )];
    let runtime = support::role_pool(pool, "console_rt", None).await;
    let config = support::app_config(&keys, released);
    let state = AppState::new(config, DatabaseDependency::Postgres(runtime)).unwrap();
    let leave = support::role_pool(pool, "console_leave_cmd", None).await;
    let state = state.with_leave_command_database(leave);
    admin.service = build_router(state);
    admin
}

/// The roster keeps a name as it was typed, here with the accent as a character of its own.
const RENEE: &str = "Rene\u{301} Han";

/// Two people, `(name, number)`, on the roster since January.
async fn two_people(admin: &Ctx) -> [String; 2] {
    let (entity, workplace, branch, unit) = structure(admin).await;
    let mut ids = Vec::new();
    for (name, number) in [(RENEE, "E-101"), ("Yoo Jin", "E-102")] {
        let mut body = employee_body(number, &branch, &unit);
        body["name"] = json!(name);
        body["hire_date"] = json!("2026-01-02");
        let (status, hired) = admin.call("POST", "/api/v1/employees", Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{hired}");
        let id = hired["employee"]["id"].as_str().unwrap().to_owned();
        let (status, bound) = admin
            .call(
                "POST",
                "/api/v1/employment-assignments",
                Some(json!({"employee_id": id, "legal_entity_id": entity, "workplace_id": workplace, "valid_from": "2026-01-02"})),
            )
            .await;
        assert_eq!(status, StatusCode::CREATED, "{bound}");
        ids.push(id);
    }
    ids.try_into().unwrap()
}

async fn send(admin: &Ctx, dry_run: bool, csv: &str) -> Value {
    import(
        admin,
        json!({"filename": "punches.csv", "csv_text": csv, "dry_run": dry_run}),
    )
    .await
}

async fn import(admin: &Ctx, body: Value) -> Value {
    let (status, receipt) = admin.call("POST", IMPORT, Some(body)).await;
    assert!(status.is_success(), "{status}: {receipt}");
    receipt
}

async fn recorded(pool: &PgPool) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM attendance_entries")
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Whom the import's access records name, one list a record.
async fn subjects(pool: &PgPool) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT after_snap->'subject_ids' FROM audit_events
          WHERE action = 'attendance.punch_import_read' ORDER BY created_at",
    )
    .fetch_all(pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_punch_row_that_names_two_people_is_held(pool: PgPool) {
    let admin = administrator(&pool).await;
    let [han, yoo] = two_people(&admin).await;
    let heading = "employee_id,employee_number,employee_name,work_date,clock_in,clock_out";
    let day = "2026-12-01,09:00,18:00";

    // Only the number and name columns were sorted: the id is still the other person's.
    for (row, code) in [
        (format!("{han},E-102,Yoo Jin"), "employee_number_mismatch"),
        (format!("{han},E-102,"), "employee_number_mismatch"),
        (
            format!("{han},E-999,Ren\u{e9} Han"),
            "employee_number_mismatch",
        ),
        (format!("{han},E-101,Yoo Jin"), "employee_name_mismatch"),
        (format!("{han},,Yoo Jin"), "employee_name_mismatch"),
        (",E-101,Yoo Jin".to_owned(), "employee_name_mismatch"),
    ] {
        for dry_run in [true, false] {
            let receipt = send(&admin, dry_run, &format!("{heading}\n{row},{day}\n")).await;
            assert_eq!(receipt["committed"], false, "{row}: {receipt}");
            assert_eq!(receipt["error_count"], 1, "{row}: {receipt}");
            let held = &receipt["errors"][0];
            assert_eq!(held["row_number"], 2, "{row}: {receipt}");
            assert_eq!(held["code"], code, "{row}: {receipt}");
            // Who was found, beside what the file says.
            let found = json!({"name": RENEE, "employee_number": "E-101"});
            assert_eq!(held["person"], found, "{row}: {receipt}");
            let said: Vec<&str> = row.split(',').collect();
            let text = |key: &str| held[key].as_str().unwrap_or_default();
            assert_eq!([text("employee_number"), text("employee_name")], said[1..]);
            assert_eq!(receipt["imported_cells"], 0, "{row}: {receipt}");
        }
    }
    assert_eq!(recorded(&pool).await, 0);
    // Every answer said something about the person its row matched.
    assert_eq!(subjects(&pool).await, vec![json!([han]); 12]);

    // The same person throughout, with the name spelled as the roster import would accept it.
    let good = format!(
        "{heading}\n{han},E-101,REN\u{c9}\u{3000}han,{day}\n,E-102,Yoo Jin,{day}\n{yoo},,,2026-12-02,09:00,18:00\n"
    );
    let receipt = send(&admin, false, &good).await;
    assert_eq!(receipt["committed"], true, "{receipt}");
    assert_eq!(receipt["imported_cells"], 3, "{receipt}");
    assert_eq!(recorded(&pool).await, 3);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_heading_the_punch_import_does_not_read_is_named(pool: PgPool) {
    let admin = administrator(&pool).await;
    let [han, _] = two_people(&admin).await;

    // The day's own person is shown by number and name, whatever the row was found by.
    let csv = format!(
        "employee_id,work_date,clock_in,clock_out,Terminal,,note\n{han},2026-12-01,05:00,23:00,gate 1,,\n"
    );
    let receipt = send(&admin, true, &csv).await;
    assert_eq!(
        receipt["unread_columns"],
        json!(["Terminal", "note"]),
        "{receipt}"
    );
    let long = &receipt["long_spans"][0];
    assert_eq!(long["employee_number"], "E-101", "{receipt}");
    assert_eq!(long["employee_name"], RENEE, "{receipt}");
    assert_eq!(receipt["unnamed_rows"], 0, "{receipt}");

    // Nothing can check the number of a row without a name.
    let known = "employee_number,work_date,clock_in\nE-101,2026-12-01,09:00\n";
    let receipt = send(&admin, true, known).await;
    assert!(receipt.get("unread_columns").is_none(), "{receipt}");
    assert_eq!(receipt["unnamed_rows"], 1, "{receipt}");

    // Two columns with one heading would leave it to the import to choose.
    for (csv, named) in [
        (
            "employee_number,employee_number,work_date,clock_in\nE-101,E-102,2026-12-01,09:00\n",
            "employee_number",
        ),
        (
            "staff no,work_date,clock_in\nE-101,2026-12-01,09:00\n",
            "staff no",
        ),
    ] {
        let body = json!({"filename": "punches.csv", "csv_text": csv, "dry_run": true});
        let (status, refused) = admin.call("POST", IMPORT, Some(body)).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        assert!(
            refused["error"]["message"]
                .as_str()
                .unwrap()
                .contains(named),
            "{refused}"
        );
    }
}

/// A workbook as a terminal's program writes it: days and times are number cells with a format.
fn workbook(rows: &[(&str, &str, f64)]) -> String {
    let mut book = umya_spreadsheet::new_file();
    let sheet = book.sheet_mut(0).unwrap();
    let headings = [
        "employee_number",
        "employee_name",
        "work_date",
        "clock_in",
        "clock_out",
    ];
    for (column, heading) in (1u32..).zip(headings) {
        sheet.cell_mut((column, 1)).set_value_string(heading);
    }
    for (line, (number, name, day)) in (2u32..).zip(rows) {
        sheet.cell_mut((1, line)).set_value_string(*number);
        sheet.cell_mut((2, line)).set_value_string(*name);
        for (column, value, format) in [
            (3, *day, "yyyy-mm-dd"),
            (4, 0.375, "hh:mm"),
            (5, 0.75, "hh:mm"),
        ] {
            sheet.cell_mut((column, line)).set_value_number(value);
            let style = sheet.style_mut((column, line));
            style.number_format_mut().set_format_code(format);
        }
    }
    let mut bytes = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut bytes).unwrap();
    STANDARD.encode(bytes)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_excel_file_is_held_and_recorded_like_a_csv(pool: PgPool) {
    let admin = administrator(&pool).await;
    two_people(&admin).await;
    let day = 46357.0;
    let send = async |dry_run: bool, file: String| {
        let body = json!({"filename": "gate.xlsx", "content_base64": file, "dry_run": dry_run});
        import(&admin, body).await
    };

    // The last day cannot be read; it still counts as one of the file's rows.
    let mixed = workbook(&[
        ("E-101", "Ren\u{e9} Han", day),
        ("E-102", "Ren\u{e9} Han", day),
        ("E-102", "Yoo Jin", 0.5),
    ]);
    for dry_run in [true, false] {
        let receipt = send(dry_run, mixed.clone()).await;
        assert_eq!(receipt["parsed_rows"], 3, "{receipt}");
        assert_eq!(receipt["committed"], false, "{receipt}");
        let held: Vec<_> = receipt["errors"].as_array().unwrap().iter().collect();
        let of = |e: &Value| {
            (
                e["row_number"].clone(),
                e["code"].clone(),
                e["employee_name"].clone(),
            )
        };
        let (own, other) = ("Yoo Jin", "Ren\u{e9} Han");
        assert!(
            held.iter()
                .any(|e| of(e) == (json!(4), json!("invalid_work_date"), json!(own)))
        );
        if dry_run {
            assert!(
                held.iter()
                    .any(|e| of(e) == (json!(3), json!("employee_name_mismatch"), json!(other)))
            );
            assert_eq!(held.len(), 2, "{receipt}");
        }
    }
    assert_eq!(recorded(&pool).await, 0);

    let good = workbook(&[("E-101", "Ren\u{e9} Han", day), ("E-102", "Yoo Jin", day)]);
    let receipt = send(false, good).await;
    assert_eq!(receipt["imported_cells"], 2, "{receipt}");
    let saved: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT work_date::text FROM attendance_entries")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(saved, ["2026-12-01"]);
}

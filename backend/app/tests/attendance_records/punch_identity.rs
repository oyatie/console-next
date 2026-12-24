// SPDX-License-Identifier: LicenseRef-Proprietary
//! A punch file names a person by id, by employee number and by name: a row whose details belong
//! to different people is held and says why, and nothing is recorded for either of them.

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

/// Two people, `(name, number)`, on the roster since January.
async fn two_people(admin: &Ctx) -> [String; 2] {
    let (entity, workplace, branch, unit) = structure(admin).await;
    let mut ids = Vec::new();
    for (name, number) in [("Ren\u{e9} Han", "E-101"), ("Yoo Jin", "E-102")] {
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
    let body = json!({"filename": "punches.csv", "csv_text": csv, "dry_run": dry_run});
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
            assert_eq!(receipt["errors"][0]["row_number"], 2, "{row}: {receipt}");
            assert_eq!(receipt["errors"][0]["code"], code, "{row}: {receipt}");
            assert_eq!(receipt["imported_cells"], 0, "{row}: {receipt}");
        }
    }
    assert_eq!(recorded(&pool).await, 0);

    // The same person throughout, with the name spelled as the roster import would accept it.
    let good = format!(
        "{heading}\n{han},E-101,RENe\u{301}  han,{day}\n,E-102,Yoo Jin,{day}\n{yoo},,,2026-12-02,09:00,18:00\n"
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

    // The day's own person has their number shown, whatever the row was found by.
    let csv = format!(
        "employee_id,work_date,clock_in,clock_out,Terminal,,note\n{han},2026-12-01,05:00,23:00,gate 1,,\n"
    );
    let receipt = send(&admin, true, &csv).await;
    assert_eq!(
        receipt["unread_columns"],
        json!(["Terminal", "note"]),
        "{receipt}"
    );
    assert_eq!(
        receipt["long_spans"][0]["employee_number"], "E-101",
        "{receipt}"
    );

    let known = "employee_number,work_date,clock_in\nE-101,2026-12-01,09:00\n";
    let receipt = send(&admin, true, known).await;
    assert!(receipt.get("unread_columns").is_none(), "{receipt}");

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

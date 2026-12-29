// SPDX-License-Identifier: LicenseRef-Proprietary
//! A file with registration numbers and no birth dates: the number says them, at the import and for people who came in
//! before it did. Every number here is made up.
use console_hr_adapter_postgres::corrections::SecondPersonContext;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::grid::GridSheet;
use sqlx::PgPool;

use crate::harness::{Importer, decisions, importer, table};
use crate::shared;

const HEADERS: [&str; 5] = ["employee_number", "name", "rrn", "hire_date", "birth_date"];

fn file() -> Vec<GridSheet> {
    vec![table(
        "Sheet1",
        0,
        &[
            &HEADERS,
            &["N-1", "Kim One", "620304-1000014", "2024-01-02", ""],
            &["N-2", "Nguyen Two", "050101-8000015", "2024-01-02", ""],
            &[
                "N-3",
                "Park Three",
                "620304-1000022",
                "2024-01-02",
                "1962-04-03",
            ],
        ],
    )]
}

/// Each person's birth date on the record and in the person's own facts.
async fn born(i: &Importer) -> Vec<(String, Option<String>, Option<String>)> {
    sqlx::query_as(
        "SELECT e.employee_number, e.birth_date::text, console_employee_facts(e.org_id, e.id)->>'birth_date' \
         FROM employees e WHERE e.org_id = $1 AND e.employee_number LIKE 'N-%' ORDER BY 1",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap()
}

fn all(dates: [Option<&str>; 3]) -> Vec<(String, Option<String>, Option<String>)> {
    ["N-1", "N-2", "N-3"]
        .into_iter()
        .zip(dates)
        .map(|(number, day)| (number.into(), day.map(Into::into), day.map(Into::into)))
        .collect()
}

const SAID: [Option<&str>; 3] = [Some("1962-03-04"), Some("2005-01-01"), Some("1962-04-03")];

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_number_says_the_birth_date_the_file_leaves_out(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    let run = i
        .preview("numbers.xlsx", &file(), &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let dry = i.dry_run(run, decisions()).await;
    let named: Vec<_> = (dry.review.items.iter())
        .filter(|item| item.reason == "birth_date_mismatch")
        .map(|item| (item.row, item.blocking))
        .collect();
    assert_eq!(named, [(Some(4), false)], "{:?}", dry.review);
    let report = i.apply(run, &dry.dry_run_digest).await.unwrap();
    assert_eq!(report.inserted, 3);
    assert_eq!(born(&i).await, all(SAID));

    // Next year's list has the first person's lunar birthday: the number is theirs, so the row goes in.
    let lunar = [
        "N-1",
        "Kim One",
        "620304-1000014",
        "2024-01-02",
        "1962-01-28",
    ];
    let next = [table("Sheet1", 0, &[&HEADERS, &lunar])];
    let report = i.load("next.xlsx", &next, decisions()).await;
    let held: Vec<_> = (report.held_rows.iter().flat_map(|row| &row.deferred))
        .map(|kept| (&*kept.field, kept.from.as_deref(), kept.to.as_deref()))
        .collect();
    assert_eq!(
        held,
        [("birth_date", Some("1962-03-04"), Some("1962-01-28"))]
    );
    assert_eq!(born(&i).await, all(SAID));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn people_already_in_get_the_birth_date_their_number_says_once(pool: PgPool) {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    let run = i
        .preview("numbers.xlsx", &file(), &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let dry = i.dry_run(run, decisions()).await;
    i.apply(run, &dry.dry_run_digest).await.unwrap();
    i.operating().await;
    // As the release before left them; the third has one of their own.
    sqlx::query(
        "UPDATE employees SET birth_date = NULL WHERE org_id = $1 AND employee_number <> 'N-3'",
    )
    .bind(i.org())
    .execute(&i.owner)
    .await
    .unwrap();
    assert_eq!(born(&i).await, all([None, None, SAID[2]]));
    let opened: Vec<(uuid::Uuid, time::OffsetDateTime)> = versions(&i).await;

    // Nothing is written for a customer who is suspended.
    status(&i, "SUSPENDED").await;
    assert_eq!(i.f.hr.fill_birth_dates_from_numbers().await.unwrap(), 0);
    status(&i, "ACTIVE").await;

    // Somebody is saving the first of them: the pass waits for nobody and gets them the next time.
    let mut saving = i.owner.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM employees WHERE org_id = $1 AND employee_number = 'N-1' FOR UPDATE")
        .bind(i.org())
        .execute(&mut *saving)
        .await
        .unwrap();
    assert_eq!(i.f.hr.fill_birth_dates_from_numbers().await.unwrap(), 1);
    assert_eq!(born(&i).await, all([None, SAID[1], SAID[2]]));
    saving.rollback().await.unwrap();
    assert_eq!(i.f.hr.fill_birth_dates_from_numbers().await.unwrap(), 1);
    assert_eq!(born(&i).await, all(SAID));

    assert_eq!(i.f.hr.fill_birth_dates_from_numbers().await.unwrap(), 0);

    // Nobody changed these people: the import can still be undone, and a page opened before the pass still saves.
    assert_eq!(versions(&i).await, opened);
    let undo = (i.f.hr.preview_import_rollback(i.f.principal.clone(), run))
        .await
        .unwrap();
    assert!(undo.blockers.is_empty(), "{:?}", undo.blockers);

    let written: Vec<(Option<uuid::Uuid>, String, serde_json::Value)> = sqlx::query_as(
        "SELECT a.actor, a.source, a.after_snap FROM audit_events a JOIN employees e ON e.id::text = a.target_id \
         WHERE a.org_id = $1 AND a.action = 'employee.correct' ORDER BY e.employee_number",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    let act = serde_json::json!({ "applied": ["birth_date"], "source": "registration_number" });
    assert_eq!(
        written,
        [
            (None, "SCHEDULER".to_owned(), act.clone()),
            (None, "SCHEDULER".to_owned(), act)
        ]
    );

    let (person, version) = opened[0];
    let save = serde_json::from_value(serde_json::json!({
        "expected_updated_at": version.format(&time::format_description::well_known::Rfc3339).unwrap(),
        "changes": { "work_email": "one@example.test" }, "reason_code": "DATA_ENTRY_ERROR",
    }))
    .unwrap();
    let passkeys = console_platform_test_support::soft_passkey::passkey_service();
    let solo = SecondPersonContext {
        other_eligible_holders: 0,
        sole_holder_refuse: false,
        routed: false,
    };
    (i.f.hr
        .correct_employee(i.f.principal.clone(), &passkeys, person, save, solo))
    .await
    .unwrap();
}

async fn versions(i: &Importer) -> Vec<(uuid::Uuid, time::OffsetDateTime)> {
    sqlx::query_as("SELECT id, updated_at FROM employees WHERE org_id = $1 ORDER BY id")
        .bind(i.org())
        .fetch_all(&i.owner)
        .await
        .unwrap()
}

async fn status(i: &Importer, status: &str) {
    sqlx::query("UPDATE organizations SET status = $2 WHERE id = $1")
        .bind(i.org())
        .bind(status)
        .execute(&i.owner)
        .await
        .unwrap();
}

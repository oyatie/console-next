#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! PEOPLE-B export: the purpose is required (a refusal is logged), the download
//! is logged before the first byte, the list filters apply, every row comes
//! (no LIMIT 10000) and the body starts with a UTF-8 BOM. Plus the exit-case
//! search and the 409 exit_case_open for a second open case.

mod support;

use console_hr_adapter_postgres::directory::read_export::ExportPurposeQuery;
use console_hr_adapter_postgres::exits::types::{ExitCaseListQuery, ReportEmployeeExitCaseRequest};
use console_hr_adapter_postgres::file_passkey::FilePasskey;
use console_hr_domain::import::form::korean_heading;
use console_hr_domain::record::Section;
use futures::StreamExt;
use serde_json::json;
use sqlx::PgPool;
use std::time::Duration;
use support::passkey::file_passkey;
use support::{access_rows, employee, no_filters, principal, query, tenant, user};
use uuid::Uuid;

fn purpose(value: Option<&str>) -> ExportPurposeQuery {
    ExportPurposeQuery {
        export_purpose: value.map(str::to_owned),
        ..Default::default()
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn export_without_a_purpose_is_refused_and_the_refusal_is_logged(pool: PgPool) {
    let t = tenant(&pool).await;
    employee(&pool, t.org, "Kim", "A-1", "ACTIVE").await;
    let hr_user = user(&pool, t.org, None).await;
    for given in [None, Some("FOR_FUN")] {
        let err =
            t.hr.export_employees_csv(principal(t.org, hr_user), no_filters(), purpose(given))
                .await
                .unwrap_err();
        assert_eq!(
            (err.status.as_u16(), err.code),
            (422, "export_purpose_required")
        );
    }
    let rows = access_rows(&pool, t.org).await;
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|(action, _, _)| action == "employee.export_refused")
    );
    let logs: i64 = sqlx::query_scalar("SELECT count(*) FROM excel_export_logs WHERE org_id = $1")
        .bind(t.org)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(logs, 0);
}

async fn ten_thousand_and_one(pool: &PgPool, org: Uuid, name: &str) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employees (org_id, company, name, employee_number, employment_status, \
         source_filename, source_sheet, source_row, source_key, raw_row, source_metadata) \
         SELECT $1, 'Test', $2 || n, 'N-' || n, 'ACTIVE', 'test.xlsx', 'Sheet', n, \
                'key-' || n, '{}', '{}' FROM generate_series(1, 10001) n",
    )
    .bind(org)
    .bind(name)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn export_logs_first_then_streams_every_filtered_row_with_a_bom(pool: PgPool) {
    let t = tenant(&pool).await;
    // 10,001 ACTIVE rows (past the old LIMIT 10000) and one EXITED row.
    ten_thousand_and_one(&pool, t.org, "=SUM(A1)").await;
    employee(&pool, t.org, "Gone", "X-1", "EXITED").await;
    let hr_user = user(&pool, t.org, None).await;

    let (file_name, chunks) =
        t.hr.export_employees_csv(
            principal(t.org, hr_user),
            query(json!({ "status": "ACTIVE" })),
            purpose(Some("INTERNAL_REVIEW")),
        )
        .await
        .unwrap();
    assert_eq!(file_name, "employees-standard.csv");
    // Logged before the first byte was read.
    let (purpose_logged, kind): (String, String) = sqlx::query_as(
        "SELECT export_purpose, export_kind FROM excel_export_logs WHERE org_id = $1",
    )
    .bind(t.org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        (purpose_logged.as_str(), kind.as_str()),
        ("INTERNAL_REVIEW", "employee_directory")
    );
    let rows = access_rows(&pool, t.org).await;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, "employee.export");
    assert_eq!(rows[0].2["export_purpose"], "INTERNAL_REVIEW");
    assert_eq!(rows[0].2["row_count"], 10_001);
    let mut expected: Vec<uuid::Uuid> = sqlx::query_scalar(
        "SELECT id FROM employees WHERE org_id=$1 AND employment_status='ACTIVE' ORDER BY id",
    )
    .bind(t.org)
    .fetch_all(&pool)
    .await
    .unwrap();
    expected.sort_unstable();
    assert_eq!(rows[0].2["subject_ids"], json!(expected));
    assert_eq!(rows[0].2["subject_count"], 10_001);

    let body = chunks
        .map(|chunk| chunk.unwrap())
        .collect::<Vec<_>>()
        .await
        .concat();
    let headed = ["name", "employee_number", "company"].map(|key| korean_heading(key).unwrap());
    assert!(body.starts_with(&format!("\u{feff}{},", headed.join(","))));
    let lines = body.trim_end().split("\r\n").collect::<Vec<_>>();
    assert_eq!(lines.len(), 1 + 10_001, "header plus every ACTIVE row");
    assert!(!body.contains("Gone"));
    // Spreadsheet formulas stay neutralised.
    assert!(lines[1].starts_with("'=SUM(A1)"), "{}", lines[1]);
}

/// The service has four connections: three downloads nobody reads yet hold one each, the log of
/// each needs the fourth for a moment.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn three_downloads_run_at_once_and_the_next_one_is_told_to_wait(pool: PgPool) {
    let t = tenant(&pool).await;
    // Far more than the pieces that wait for a reader.
    ten_thousand_and_one(&pool, t.org, &"n".repeat(90)).await;
    let hr_user = user(&pool, t.org, None).await;
    let download = || {
        let columns = ExportPurposeQuery {
            columns: Some("name,employee_number".into()),
            ..purpose(Some("INTERNAL_REVIEW"))
        };
        (t.hr).export_employees_csv(principal(t.org, hr_user), no_filters(), columns)
    };
    let (a, b, c) = tokio::join!(download(), download(), download());
    let mut open = vec![a.unwrap().1, b.unwrap().1, c.unwrap().1];

    let busy = download().await.err().expect("a fourth download ran");
    assert_eq!((busy.status.as_u16(), busy.code), (429, "export_busy"));
    let sheet = |section| {
        let (hr, given) = (principal(t.org, hr_user), Some("INTERNAL_REVIEW"));
        (t.hr).record_section_sheet(hr, section, None, None, given, FilePasskey::default())
    };
    let busy = sheet(Section::Language).await.unwrap_err();
    assert_eq!((busy.status.as_u16(), busy.code), (429, "export_busy"));
    // Who brings no passkey hears that, and takes nobody's place.
    let phones = ExportPurposeQuery {
        columns: Some("name,phone".into()),
        ..purpose(Some("INTERNAL_REVIEW"))
    };
    let phones = (t.hr).export_employees_csv(principal(t.org, hr_user), no_filters(), phones);
    assert_eq!(phones.await.unwrap_err().code, "step_up_required");
    let family = sheet(Section::Family).await.unwrap_err();
    assert_eq!(family.code, "step_up_required");
    // Everybody else is still answered meanwhile.
    let listed = t.hr.list_employees(principal(t.org, hr_user), no_filters());
    assert_eq!(listed.await.unwrap().total, 10_001);

    // Somebody closes the page: the place is free again.
    drop(open.pop());
    let next = loop {
        match download().await {
            Ok((_, chunks)) => break chunks,
            Err(busy) => assert_eq!(busy.code, "export_busy"),
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    };
    open.push(next);
    let read = futures::future::join_all(open.into_iter().map(|chunks| async move {
        let sizes = chunks.map(|chunk| {
            let chunk = chunk.unwrap();
            (chunk.len(), chunk.matches("\r\n").count())
        });
        sizes.collect::<Vec<_>>().await
    }));
    for chunks in read.await {
        assert_eq!(chunks.iter().map(|c| c.1).sum::<usize>(), 1 + 10_001);
        // Rows leave as they come: no piece grows with the list.
        assert!(chunks.iter().all(|c| c.0 < 66_000), "{chunks:?}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn both_export_layouts_record_exact_filtered_subjects_from_the_stream_snapshot(pool: PgPool) {
    let t = tenant(&pool).await;
    let included = employee(&pool, t.org, "Included", "IN-1", "ACTIVE").await;
    let excluded = employee(&pool, t.org, "Excluded", "OUT-1", "EXITED").await;
    let reader = user(&pool, t.org, None).await;
    for layout in [None, Some("register")] {
        let file = ["employees/export", "register", "INTERNAL_REVIEW"];
        let passkey = file_passkey(&pool, t.org, reader, &file).await;
        sqlx::query("UPDATE employees SET name='Included',employment_status='ACTIVE' WHERE id=$1")
            .bind(included)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE employees SET employment_status='EXITED' WHERE id=$1")
            .bind(excluded)
            .execute(&pool)
            .await
            .unwrap();
        let (_, chunks) =
            t.hr.export_employees_csv(
                principal(t.org, reader),
                query(json!({"status":"ACTIVE"})),
                ExportPurposeQuery {
                    export_purpose: Some("INTERNAL_REVIEW".into()),
                    layout: layout.map(str::to_owned),
                    passkey,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
        // A concurrent change after admission must not change who leaves the system.
        sqlx::query("UPDATE employees SET name='Changed',employment_status='EXITED' WHERE id=$1")
            .bind(included)
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("UPDATE employees SET employment_status='ACTIVE' WHERE id=$1")
            .bind(excluded)
            .execute(&pool)
            .await
            .unwrap();
        let body = chunks
            .map(|chunk| chunk.unwrap())
            .collect::<Vec<_>>()
            .await
            .concat();
        assert!(body.contains("Included"));
        assert!(!body.contains("Excluded"));
        let rows = access_rows(&pool, t.org).await;
        let after = &rows.last().unwrap().2;
        assert_eq!(after["subject_ids"], json!([included]));
        assert_eq!(after["subject_count"], 1);
        assert_eq!(after["export_purpose"], "INTERNAL_REVIEW");
    }
}

/// The people ticked, or everybody but those ticked off; the record says which list it was and
/// what the file is called.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_ticked_people_leave_and_the_record_names_the_file_and_the_filter(pool: PgPool) {
    let t = tenant(&pool).await;
    let kim = employee(&pool, t.org, "Kim", "A-1", "ACTIVE").await;
    let lee = employee(&pool, t.org, "Lee", "A-2", "ACTIVE").await;
    employee(&pool, t.org, "Choi", "A-3", "ACTIVE").await;
    employee(&pool, t.org, "Gone", "A-4", "EXITED").await;
    let hr_user = user(&pool, t.org, None).await;
    let taken = |filter: serde_json::Value, excluded: Option<String>, name: &str| {
        let wanted = ExportPurposeQuery {
            columns: Some("employee_number".into()),
            exclude_ids: excluded,
            file_name: Some(name.to_owned()),
            ..purpose(Some("INTERNAL_REVIEW"))
        };
        let filter = query(filter);
        let hr = &t.hr;
        async move {
            let (_, chunks) = (hr
                .export_employees_csv(principal(t.org, hr_user), filter, wanted)
                .await)
                .map_err(|e| e.status.as_u16())?;
            let body = chunks
                .map(Result::unwrap)
                .collect::<Vec<_>>()
                .await
                .concat();
            let mut rows: Vec<_> = (body.trim_end().split("\r\n").skip(1))
                .map(str::to_owned)
                .collect();
            rows.sort();
            Ok::<_, u16>(rows)
        }
    };
    let ticked = json!({ "ids": format!("{kim},{lee}") });
    assert_eq!(
        taken(ticked, None, "Staff.xlsx").await.unwrap(),
        ["A-1", "A-2"]
    );
    let working = json!({ "status": "ACTIVE", "search": "A-" });
    let but_lee = taken(working.clone(), Some(lee.to_string()), "Staff.xlsx").await;
    assert_eq!(but_lee.unwrap(), ["A-1", "A-3"]);
    assert_eq!(taken(working, None, "../Staff.xlsx").await, Err(422));

    let rows = access_rows(&pool, t.org).await;
    assert_eq!(rows.len(), 2);
    let said = |n: usize| {
        (
            &rows[n].2["filter"],
            &rows[n].2["row_count"],
            &rows[n].2["file_name"],
        )
    };
    let (two, name) = (json!(2), json!("Staff.xlsx"));
    assert_eq!(said(0), (&json!({ "ids": 2 }), &two, &name));
    let filter = json!({ "status": "ACTIVE", "search": true, "excluded": 1 });
    assert_eq!(said(1), (&filter, &two, &name));
    assert!(
        rows[1].2.get("passkey_verified").is_none(),
        "nothing personal in it"
    );
    let logged: Vec<String> =
        sqlx::query_scalar("SELECT DISTINCT file_name FROM excel_export_logs WHERE org_id = $1")
            .bind(t.org)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(logged, ["Staff.xlsx"]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_open_exit_case_is_409_naming_the_first_and_cases_are_searchable(pool: PgPool) {
    let t = tenant(&pool).await;
    let kim = employee(&pool, t.org, "Kim Minsu", "K-7", "ACTIVE").await;
    employee(&pool, t.org, "Lee", "L-1", "ACTIVE").await;
    let hr_user = user(&pool, t.org, None).await;
    let report = |key: &str| {
        t.hr.report_exit_case(
            principal(t.org, hr_user),
            key.to_owned(),
            ReportEmployeeExitCaseRequest {
                employee_id: kim,
                branch_id: None,
                absence_alert_id: None,
                effective_exit_date: "2026-10-31".to_owned(),
                site_manager_note: "resigned".to_owned(),
                exit_reason_code: None,
            },
        )
    };
    let (_, first) = report("exit-report-key-0001").await.unwrap();
    let err = report("exit-report-key-0002").await.unwrap_err();
    assert_eq!((err.status.as_u16(), err.code), (409, "exit_case_open"));
    let open = &err.refusals.unwrap()[0];
    assert_eq!(open["case_id"], first["id"]);
    assert_eq!(open["reported_by"], hr_user.as_uuid().to_string());
    assert!(open["reported_at"].is_string());

    let search = |text: &str| {
        let query: ExitCaseListQuery = serde_json::from_value(json!({ "search": text })).unwrap();
        t.hr.list_exit_cases(principal(t.org, hr_user), query)
    };
    for hit in ["minsu", "K-7"] {
        let page = search(hit).await.unwrap();
        assert_eq!(page.total, 1, "{hit}");
    }
    assert_eq!(search("Lee").await.unwrap().total, 0);
}

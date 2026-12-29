//! UX-R3 IMPORT r3:hire-17: `import.apply.max_rows` counts current people;
//! a former-employee sheet comes in the same run apart from the cap.

use console_hr_adapter_postgres::import::cells_repair::ImportCellsRepairRequest;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use sqlx::PgPool;

use crate::harness::{Importer, decisions, importer, map, table};

async fn cap(i: &Importer, max: i64) {
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) \
         VALUES ($1, 'import.apply.max_rows', to_jsonb($3::BIGINT), $2, 'TEST')",
    )
    .bind(i.org())
    .bind(*i.f.principal.user_id.as_uuid())
    .bind(max)
    .execute(&i.owner)
    .await
    .unwrap();
}

fn sheet(head: &[&str], body: &[Vec<String>]) -> Vec<Vec<String>> {
    std::iter::once(head.iter().map(|h| (*h).to_owned()).collect())
        .chain(body.iter().cloned())
        .collect()
}

fn view(rows: &[Vec<String>]) -> Vec<Vec<&str>> {
    rows.iter()
        .map(|r| r.iter().map(String::as_str).collect())
        .collect()
}

/// `current` people on a "current employees" sheet and `former` on a "former
/// employees" sheet (an exit date each).
async fn run(i: &Importer, current: usize, former: usize) -> uuid::Uuid {
    let staff: Vec<Vec<String>> = (0..current)
        .map(|n| vec![format!("E-{n}"), format!("직원{n}"), "2024-03-04".into()])
        .collect();
    let left: Vec<Vec<String>> = (0..former)
        .map(|n| {
            vec![
                format!("X-{n}"),
                format!("퇴직{n}"),
                "2015-03-02".into(),
                "2025-01-28".into(),
            ]
        })
        .collect();
    let staff = sheet(&["사번", "성명", "입사일"], &staff);
    let left = sheet(&["사번", "성명", "입사일", "퇴사일"], &left);
    let (staff, left) = (view(&staff), view(&left));
    let staff: Vec<&[&str]> = staff.iter().map(Vec::as_slice).collect();
    let left: Vec<&[&str]> = left.iter().map(Vec::as_slice).collect();
    i.preview(
        "명부.xlsx",
        &[table("재직자", 0, &staff), table("퇴사자", 0, &left)],
        &WorkbookMappingRequest::default(),
    )
    .await
    .unwrap()
    .run_id
}

/// regression (r3:hire-17): 100 current people and a former-employee sheet
/// under a cap of 100 were refused as 103 rows; the only way through
/// was to skip the former-employee sheet.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn regression_former_employees_do_not_count_against_the_row_cap(pool: PgPool) {
    let i = importer(pool).await;
    cap(&i, 100).await;
    let run = run(&i, 100, 3).await;
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!(plan.candidate_rows, 103);
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(
        report.inserted, 103,
        "staff and former employees in one pass"
    );
}

/// The cap still holds for current people: 101 over a cap of 100 is 422
/// `import_row_limit` naming 101 rows (the former employees apart), nothing
/// stored.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn current_people_over_the_cap_are_still_refused(pool: PgPool) {
    let i = importer(pool).await;
    cap(&i, 100).await;
    let run = run(&i, 101, 3).await;
    let refused = i.try_dry_run(run, decisions()).await.unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (422, "import_row_limit")
    );
    let named = refused.refusals.unwrap();
    assert_eq!(
        (named[0]["max"].clone(), named[0]["rows"].clone()),
        (100.into(), 101.into())
    );
    let status: String = sqlx::query_scalar("SELECT status FROM data_import_runs WHERE id = $1")
        .bind(run)
        .fetch_one(&i.owner)
        .await
        .unwrap();
    assert_eq!(status, "PREVIEWED");
    assert_eq!(
        i.count("SELECT count(*) FROM employees WHERE org_id = $1")
            .await,
        0
    );
}

/// Text in an exit column holds a person, so the cap never stops the question what it means; who
/// is said to work here counts.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_held_person_counts_once_they_are_said_to_work_here(pool: PgPool) {
    let i = importer(pool).await;
    cap(&i, 100).await;
    let head = ["employee_number", "name", "hire_date", "Last working day"];
    let staff: Vec<Vec<String>> = (0..101)
        .map(|n| [&format!("E-{n}"), "Synthetic", "2024-03-04", "still here"].map(str::to_owned))
        .map(Vec::from)
        .collect();
    let staff = sheet(&head, &staff);
    let staff = view(&staff);
    let staff: Vec<&[&str]> = staff.iter().map(Vec::as_slice).collect();
    let file = [table("Staff", 0, &staff)];
    let ours = WorkbookMappingRequest::default();
    let run = i.preview("a.xlsx", &file, &ours).await.unwrap().run_id;
    let asked = i.dry_run(run, decisions()).await;
    let answer = async |rows: std::ops::Range<usize>, text: &str| {
        let fix = map(&[("exit_date:D", text.to_owned())]);
        let cells = asked.rows[rows].iter();
        let cells = cells.map(|row| (row.source_key.clone(), fix.clone()));
        let request = ImportCellsRepairRequest {
            cells: cells.collect(),
        };
        let caller = i.f.principal.clone();
        let repair = i.f.hr.repair_import_cells(caller, run, request);
        repair.await.unwrap();
    };
    answer(0..101, "not_exit").await;
    let refused = i.try_dry_run(run, decisions()).await.unwrap_err();
    assert_eq!(refused.code, "import_row_limit");
    answer(0..1, "2026-02-28").await;
    let plan = i.dry_run(run, decisions()).await;
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(report.inserted, 101);
}

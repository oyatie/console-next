#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! TS-15 for the roster import: apply is cut mid-transaction (inside the
//! batch, inside the settle that follows it, and by an outside terminate of a
//! long batch — a database restart as the app sees it). Nothing is half
//! applied, and re-applying the same dry run finishes it exactly once.

use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[path = "support/chaos.rs"]
mod chaos;
#[path = "support/driver_slots.rs"]
mod driver_slots;
#[path = "support/http.rs"]
mod support;
use chaos::{arm_kill, arm_slow, disarm, kill_running};
use support::{Ctx, audits, count, ctx, structure, tenant};

#[path = "../../crates/hr/adapter-postgres/tests/support/confirmed_mapping.rs"]
mod confirmation;

const ADMIN: &[&str] = &["SUPER_ADMIN"];
const ROWS: usize = 105;

fn roster() -> (Vec<u8>, Vec<console_hr_domain::import::grid::GridSheet>) {
    use console_hr_domain::import::grid::{Cell, GridRow, GridSheet};
    let cells = |values: &[String]| {
        values
            .iter()
            .enumerate()
            .map(|(c, value)| (c as u32, Cell::Text(value.clone())))
            .collect()
    };
    // A new person needs a registration number, which this server has no vault to seal; pending
    // hires whose number is not issued yet are the people an import takes without one.
    let mut rows = vec![GridRow {
        index: 0,
        cells: cells(&["성명", "사번", "입사일", "재직상태", "신분증유형"].map(String::from)),
    }];
    rows.extend((0..ROWS).map(|row| GridRow {
        index: row as u32 + 1,
        cells: cells(&[
            format!("Imported {row}"),
            format!("IM-{row:03}"),
            "2099-01-02".into(),
            "PRE_HIRE".into(),
            "NOT_ISSUED".into(),
        ]),
    }));
    let mut book = umya_spreadsheet::new_file();
    let sheet = book.sheet_by_name_mut("Sheet1").unwrap();
    for row in &rows {
        for (column, cell) in &row.cells {
            sheet
                .cell_mut((*column + 1, row.index + 1))
                .set_value(cell.text());
        }
    }
    let mut out = Vec::new();
    umya_spreadsheet::writer::xlsx::write_writer(&book, &mut out).unwrap();
    (
        out,
        vec![GridSheet {
            hidden_columns: Vec::new(),
            name: "Sheet1".into(),
            rows,
        }],
    )
}

/// Preview + dry run; returns (apply URI, apply body).
async fn dry_run(ctx: &Ctx) -> (String, Value) {
    let boundary = "chaosboundary";
    let (bytes, sheets) = roster();
    let mapping = serde_json::to_string(&confirmation::confirmed_mapping(
        &sheets,
        &Default::default(),
        &Default::default(),
    ))
    .unwrap();
    let mut body = Vec::new();
    for (name, value) in [
        ("mapping", mapping.as_str()),
        ("pay_period_start", "2026-01-01"),
        ("pay_period_end", "2026-01-31"),
    ] {
        body.extend(
            format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n"
            )
            .into_bytes(),
        );
    }
    body.extend(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"명부.xlsx\"\r\n\
             Content-Type: application/vnd.openxmlformats-officedocument.spreadsheetml.sheet\r\n\r\n"
        )
        .into_bytes(),
    );
    body.extend(bytes);
    body.extend(format!("\r\n--{boundary}--\r\n").into_bytes());
    let content = format!("multipart/form-data; boundary={boundary}");
    let (status, preview) = ctx
        .raw(
            "POST",
            "/api/v1/employees/import/preview",
            &content,
            Some(body),
            Some(Uuid::new_v4()),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{preview}");
    let run = preview["run_id"].as_str().unwrap().to_owned();
    let (status, summary) = ctx
        .call(
            "POST",
            &format!("/api/v1/employees/import/{run}/dry-run"),
            Some(json!({})),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{summary}");
    (
        format!("/api/v1/employees/import/{run}/apply"),
        json!({ "dry_run_digest": summary["dry_run_digest"] }),
    )
}

async fn run_status(pool: &PgPool, org: Uuid) -> String {
    sqlx::query_scalar(
        "SELECT status FROM data_import_runs WHERE org_id = $1 AND entity_type = 'employee_hr'",
    )
    .bind(org)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn setup(pool: &PgPool) -> (Uuid, Ctx, String, Value) {
    let (org, user) = tenant(pool, ADMIN).await;
    let ctx = ctx(pool, org, user, ADMIN, None).await;
    structure(&ctx).await;
    let (apply, body) = dry_run(&ctx).await;
    (org, ctx, apply, body)
}

/// A request timeout does not stop the detached driver; observe its terminal result.
async fn finished_job(ctx: &Ctx, apply: &str, expected: &str) -> Value {
    tokio::time::timeout(std::time::Duration::from_secs(60), async {
        loop {
            let (status, job) = ctx.call("GET", apply, None).await;
            assert_eq!(status, StatusCode::OK, "{job}");
            if matches!(job["state"].as_str(), Some("done" | "failed")) {
                assert_eq!(job["state"], expected, "{job}");
                return job;
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
    })
    .await
    .expect("the detached driver did not finish")
}

/// Re-applies until done; the run ends APPLIED with ROWS people, once.
async fn finishes_once(pool: &PgPool, org: Uuid, ctx: &Ctx, apply: &str, body: &Value) {
    let (status, mut report) = ctx.call("POST", apply, Some(body.clone())).await;
    if status == StatusCode::SERVICE_UNAVAILABLE && report["error"]["code"] == "unavailable" {
        report = finished_job(ctx, apply, "done").await["report"].clone();
    } else {
        assert_eq!(status, StatusCode::OK, "{report}");
    }
    let rows_before: Vec<(Uuid, Value)> =
        sqlx::query_as("SELECT id, to_jsonb(e) FROM employees e WHERE org_id=$1 ORDER BY id")
            .bind(org)
            .fetch_all(pool)
            .await
            .unwrap();
    let (status, replay) = ctx.call("POST", apply, Some(body.clone())).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a replay returns the stored report: {replay}"
    );
    assert_eq!(replay, report);
    let rows_after: Vec<(Uuid, Value)> =
        sqlx::query_as("SELECT id, to_jsonb(e) FROM employees e WHERE org_id=$1 ORDER BY id")
            .bind(org)
            .fetch_all(pool)
            .await
            .unwrap();
    assert_eq!(
        rows_after, rows_before,
        "a replay preserves every stored employee field"
    );
    assert_eq!(run_status(pool, org).await, "APPLIED");
    assert_eq!(count(pool, "employees", org).await, ROWS as i64);
    assert_eq!(
        audits(pool, org, "employee.import.settle").await,
        ROWS.div_ceil(console_hr_adapter_postgres::import::settle::SETTLE_CHUNK_ROWS) as i64,
        "each chunk settled once"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn apply_killed_inside_the_batch_writes_nothing_and_reapplies_once(pool: PgPool) {
    let _slots = driver_slots::every_driver_slot().await;
    let (org, ctx, apply, body) = setup(&pool).await;
    arm_kill(&pool, "employees", "AFTER INSERT", "true").await;
    let (status, died) = ctx.call("POST", &apply, Some(body.clone())).await;
    assert!(status.is_server_error(), "{status} {died}");
    finished_job(&ctx, &apply, "failed").await;
    assert_eq!(count(&pool, "employees", org).await, 0, "no half write");
    assert_eq!(run_status(&pool, org).await, "DRY_RUN");
    disarm(&pool).await;
    finishes_once(&pool, org, &ctx, &apply, &body).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn apply_killed_in_the_settle_is_finished_by_the_reapply(pool: PgPool) {
    let _slots = driver_slots::every_driver_slot().await;
    let (org, ctx, apply, body) = setup(&pool).await;
    arm_kill(
        &pool,
        "audit_events",
        "AFTER INSERT",
        "NEW.action = 'employee.import.settle' AND NEW.after_snap->>'inserted' = '5'",
    )
    .await;
    let (status, died) = ctx.call("POST", &apply, Some(body.clone())).await;
    assert!(status.is_server_error(), "{status} {died}");
    finished_job(&ctx, &apply, "failed").await;
    assert_eq!(audits(&pool, org, "employee.import.settle").await, 0);
    assert_eq!(
        count(&pool, "employees", org).await,
        0,
        "settle failure must roll back the batch too"
    );
    assert_eq!(count(&pool, "import_run_row_snapshots", org).await, 0);
    assert_eq!(count(&pool, "import_run_effects", org).await, 0);
    assert_eq!(count(&pool, "employee_person_bindings", org).await, 0);
    assert_eq!(audits(&pool, org, "data_import.apply").await, 0);
    assert_eq!(run_status(&pool, org).await, "DRY_RUN");
    disarm(&pool).await;
    finishes_once(&pool, org, &ctx, &apply, &body).await;
}

/// A long batch terminated from outside (what a restart does to the app's
/// connection): nothing of it stays, and the reapply finishes the run.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn apply_terminated_from_outside_mid_batch_writes_nothing_and_reapplies_once(pool: PgPool) {
    let _slots = driver_slots::every_driver_slot().await;
    let (org, ctx, apply, body) = setup(&pool).await;
    arm_slow(&pool, "employees", "AFTER INSERT", "true", 0.5).await;
    let killer = async {
        for _ in 0..200 {
            if kill_running(&pool, "apply_employee_import_batch").await > 0 {
                return true;
            }
            tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        }
        false
    };
    let ((status, died), killed) =
        tokio::join!(ctx.call("POST", &apply, Some(body.clone())), killer);
    assert!(killed, "the batch never showed up in pg_stat_activity");
    assert!(status.is_server_error(), "{status} {died}");
    finished_job(&ctx, &apply, "failed").await;
    assert_eq!(count(&pool, "employees", org).await, 0, "no half write");
    assert_eq!(run_status(&pool, org).await, "DRY_RUN");
    disarm(&pool).await;
    finishes_once(&pool, org, &ctx, &apply, &body).await;
}

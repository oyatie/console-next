// SPDX-License-Identifier: LicenseRef-Proprietary
//! A payslip prints the unit and title the person held at the period end, as the calculation
//! stored them: a transfer and a unit rename between calculation and issue change nothing. A
//! calculation an earlier release wrote, without labels, still issues, with today's labels.
//! Whether a salary account is on file is read at issue, never from the line.
use super::places::user;
use super::seed::*;
use console_payroll_adapter_postgres::lifecycle::{
    calculate_run_in_tx, issuance::calculation_labels_in_tx, load_payslip_issuance_in_tx,
};
use console_platform_test_support::{bank_account::seed_bank_account, runtime_role_pool};
use serde_json::json;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

async fn name_unit(pool: &PgPool, org: Uuid, unit: Uuid, version: i64, name: &str) {
    let actor = user(pool, org).await;
    sqlx::query(
        "INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) \
         VALUES ($1,$2,$3,gen_random_uuid(),$4,decode(repeat('00',32),'hex'),jsonb_build_object('name',$5::text),'{}')",
    )
    .bind(org).bind(unit).bind(version).bind(actor).bind(name)
    .execute(pool).await.unwrap();
}

async fn named_unit(pool: &PgPool, org: Uuid, name: &str) -> Uuid {
    let unit = super::places::unit(pool, org).await;
    name_unit(pool, org, unit, 1, name).await;
    unit
}

async fn title(pool: &PgPool, org: Uuid, label: &str) -> Uuid {
    let by = user(pool, org).await;
    sqlx::query_scalar(
        "INSERT INTO job_titles (org_id,label,created_by,kind) VALUES ($1,$2,$3,'TITLE') RETURNING id",
    )
    .bind(org)
    .bind(label)
    .bind(by)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// An employee in `unit` with `title`, linked to an account that receives the payslip, and a
/// line of the run that names their department.
async fn placed_line(pool: &PgPool, f: &Fixture, key: &str, (unit, title): (Uuid, Uuid)) -> Uuid {
    let employee = seed_employee(pool, f.org, key, key).await;
    sqlx::query("UPDATE employees SET org_unit_id = $2, job_title_id = $3 WHERE id = $1")
        .bind(employee)
        .bind(unit)
        .bind(title)
        .execute(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users (id, display_name, roles, org_id, employee_id) VALUES (gen_random_uuid(), $1, ARRAY['MEMBER'], $2, $3)")
        .bind(key).bind(f.org).bind(employee)
        .execute(pool).await.unwrap();
    sqlx::query_scalar(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, employee_display_name, \
           employee_company, attendance_source_row_count, gross_pay_source_present, nts_tax_row_status, \
           source_data_import_row_ids, org_unit_id) \
         VALUES ($1, $2, $3, $4, $4, 'SAE', 1, true, 'VERIFIED_SOURCE_ROW', $5, $6) RETURNING id",
    )
    .bind(f.org).bind(f.run).bind(employee).bind(key).bind(vec![verified_row(pool, f.org, key).await]).bind(unit)
    .fetch_one(pool).await.unwrap()
}

/// An import row whose verified payroll figures the calculation reads.
async fn verified_row(pool: &PgPool, org: Uuid, key: &str) -> Uuid {
    let import: Uuid = sqlx::query_scalar(
        "INSERT INTO data_import_runs (org_id, entity_type, status, source_filename, source_format, source_sha256, \
           pay_period_start, pay_period_end) \
         VALUES ($1, 'employee_hr', 'DRY_RUN', 'payroll-source.xlsx', 'xlsx', repeat('0', 64), $2, $3) RETURNING id",
    )
    .bind(org).bind(PERIOD_START).bind(PERIOD_END)
    .fetch_one(pool).await.unwrap();
    let payroll = json!({"payroll": {"monthly_gross_pay_won": 3_000_000, "nts_tax_row": {
        "table_version": "fixture-row-v1", "monthly_income_tax_won": 74_350, "local_income_tax_won": 7_430}}});
    sqlx::query_scalar(
        "INSERT INTO data_import_rows (org_id, run_id, source_sheet, source_row, source_key, row_status, canonical_row) \
         VALUES ($1, $2, 'pay', 2, $3, 'CANDIDATE', $4) RETURNING id",
    )
    .bind(org).bind(import).bind(key).bind(payroll)
    .fetch_one(pool).await.unwrap()
}

async fn runtime_tx(rt: &PgPool, org: Uuid) -> Transaction<'_, Postgres> {
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payslip_prints_the_period_end_unit_and_title_the_calculation_stored(pool: PgPool) {
    let f = seed_org_and_run(&pool).await;
    let rt = runtime_role_pool(&pool).await;
    let (sales, support) = (
        named_unit(&pool, f.org, "Sales").await,
        named_unit(&pool, f.org, "Support").await,
    );
    let (analyst, lead) = (
        title(&pool, f.org, "Analyst").await,
        title(&pool, f.org, "Lead").await,
    );
    let line = placed_line(&pool, &f, "emp-1", (sales, analyst)).await;
    // Promoted to Lead in July, recorded before June is calculated: June still prints Analyst.
    let recorder = user(&pool, f.org).await;
    sqlx::query(
        "INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,from_status,to_status,from_job_title_id, \
           to_job_title_id,effective_date,comment,created_by,state) \
         SELECT org_id,employee_id,'PROMOTE','ACTIVE','ACTIVE',$2,$3,'2026-07-15','Promotion',$4,'APPLIED' \
         FROM payroll_draft_lines WHERE id = $1",
    )
    .bind(line).bind(analyst).bind(lead).bind(recorder)
    .execute(&pool).await.unwrap();
    sqlx::query("UPDATE employees SET job_title_id = $2 WHERE id = (SELECT employee_id FROM payroll_draft_lines WHERE id = $1)")
        .bind(line).bind(lead)
        .execute(&pool).await.unwrap();
    sqlx::query("UPDATE payroll_draft_runs SET status = 'ATTENDANCE_CLOSED' WHERE id = $1")
        .bind(f.run)
        .execute(&pool)
        .await
        .unwrap();
    let mut tx = runtime_tx(&rt, f.org).await;
    let outcome = calculate_run_in_tx(&mut tx, f.run).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!((outcome.calculated_lines, outcome.blocked_lines), (1, 0));

    // After the calculation the person moves to Support as Lead, and Sales is renamed.
    sqlx::query("UPDATE employees SET org_unit_id = $2, job_title_id = $3 WHERE id = (SELECT employee_id FROM payroll_draft_lines WHERE id = $1)")
        .bind(line).bind(support).bind(lead)
        .execute(&pool).await.unwrap();
    name_unit(&pool, f.org, sales, 2, "Revenue").await;
    let account = async |line: Uuid| {
        let employee: Uuid =
            sqlx::query_scalar("SELECT employee_id FROM payroll_draft_lines WHERE id = $1")
                .bind(line)
                .fetch_one(&pool)
                .await
                .unwrap();
        seed_bank_account(&pool, f.org, employee, recorder, true).await;
        employee
    };
    // Their salary account is entered after the line was made without one.
    account(line).await;
    // A line an earlier release calculated, whose calculation stored no labels.
    let older = placed_line(&pool, &f, "emp-2", (support, lead)).await;
    sqlx::query(
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, deductions, \
           total_deductions_won, net_won, tax_table_version) \
         SELECT org_id, run_id, $2, version, gross_won, deductions, total_deductions_won, net_won, tax_table_version \
         FROM payroll_line_calculations WHERE line_id = $1",
    )
    .bind(line).bind(older)
    .execute(&pool).await.unwrap();
    sqlx::query("UPDATE payroll_draft_lines SET calculation_status = (SELECT calculation_status FROM payroll_draft_lines WHERE id = $1) WHERE id = $2")
        .bind(line).bind(older)
        .execute(&pool).await.unwrap();
    // The other line was made with an account, which its owner has since reported as changed.
    let employee = account(older).await;
    sqlx::query("UPDATE employee_bank_accounts SET reported_at = now() WHERE employee_id = $1")
        .bind(employee)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE payroll_draft_lines SET bank_account_registered = true WHERE id = $1")
        .bind(older)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("UPDATE payroll_draft_runs SET status = 'PAID' WHERE id = $1")
        .bind(f.run)
        .execute(&pool)
        .await
        .unwrap();

    let mut tx = runtime_tx(&rt, f.org).await;
    let (_, lines) = load_payslip_issuance_in_tx(&mut tx, f.run).await.unwrap();
    let labels = calculation_labels_in_tx(&mut tx, f.run).await.unwrap();
    let today: time::Date = sqlx::query_scalar("SELECT entity_today()")
        .fetch_one(tx.as_mut())
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    let mut printed: Vec<_> = lines
        .iter()
        .map(|l| {
            (
                l.line_id,
                l.org_unit.clone(),
                l.position.clone(),
                l.labels_as_of,
                l.bank_account_registered,
            )
        })
        .collect();
    printed.sort();
    let mut expected = vec![
        (
            line,
            Some("Sales".to_owned()),
            Some("Analyst".to_owned()),
            PERIOD_END,
            true,
        ),
        (
            older,
            Some("Support".to_owned()),
            Some("Lead".to_owned()),
            today,
            false,
        ),
    ];
    expected.sort();
    assert_eq!(printed, expected);
    // The solo consent hashes these: what the payslips will print.
    let mut stored = vec![
        json!([line, "2026-06-30", "Sales", 1, "Analyst"]),
        json!([older, null, null, null, null]),
    ];
    stored.sort_by_key(|row| row[0].as_str().unwrap().to_owned());
    assert_eq!(labels, json!(stored));
}

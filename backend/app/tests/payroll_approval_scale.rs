// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! What a submitted run costs the database in its approver's list and on its document: its
//! calculation is read once, not again for each person it pays, while the database knows how large
//! its tables are, but nothing of what they hold, as after a VACUUM without an ANALYZE.
#[path = "../../crates/payroll/rest/tests/support/statement_cost.rs"]
mod cost;
#[path = "support/approvals.rs"]
mod fixtures;
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "support/http.rs"]
mod http;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../test-support/person_fixtures.rs"]
mod people;

use ::http::StatusCode;
use console_kernel_core::OrgId;
use cost::{Cost, EXPLAINED, NO_AUTOVACUUM};
use sqlx::PgPool;
use tracing::instrument::WithSubscriber as _;
use uuid::Uuid;

/// Everyone paid 3,000,000 won, calculated a second time, with four hours of overtime that were confirmed and get
/// nothing.
async fn calculated_lines(pool: &PgPool, org: Uuid, run: Uuid, people: i32) {
    for statement in [
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_source_key, employee_display_name, \
           employee_company, gross_pay_source_present, net_pay_source_present, bank_account_registered, \
           nts_tax_row_status, calculation_status) \
         SELECT $1, $2, n::text, 'Person ' || n, 'Synthetic Co.', true, true, true, 'VERIFIED_SOURCE_ROW', \
           'READY_FOR_REVIEW' FROM generate_series(1, $3) n",
        "INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, deductions, \
           total_deductions_won, net_won, tax_table_version) \
         SELECT l.org_id, l.run_id, l.id, version, 3000000, '[]', 0, 3000000, 'NTS-2026' \
         FROM payroll_draft_lines l CROSS JOIN generate_series(1, 2) version \
         WHERE l.org_id = $1 AND l.run_id = $2 AND $3 > 0",
        "INSERT INTO payroll_run_exceptions (org_id, run_id, line_id, employee_display_name, kind, severity, \
           summary_ko, detail, status, resolved_by, resolved_at) \
         SELECT l.org_id, l.run_id, l.id, l.employee_display_name, 'OVERTIME_ALLOWANCE', 'warn', 'Check', \
           '{\"overtime_minutes\": 240}', 'CONFIRMED', r.submitted_by, now() \
         FROM payroll_draft_lines l JOIN payroll_draft_runs r ON r.id = l.run_id \
         WHERE l.org_id = $1 AND l.run_id = $2 AND $3 > 0",
    ] {
        sqlx::query(statement)
            .bind(org)
            .bind(run)
            .bind(people)
            .execute(pool)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approver_reads_a_run_once_however_many_it_pays(pool: PgPool) {
    sqlx::raw_sql(NO_AUTOVACUUM).execute(&pool).await.unwrap();
    let (org, maker, approver) = fixtures::setup(&pool).await;
    let levels = ["view", "edit", "approve"];
    pay_view::grant_pay_levels(&pool, OrgId::from_uuid(org), approver, &levels).await;
    sqlx::raw_sql("ANALYZE").execute(&pool).await.unwrap();
    let mut costs = Vec::new();
    for people in [30, 300] {
        let (maker, label) = (*maker.as_uuid(), format!("Finance {people}"));
        let run = fixtures::payroll_run(&pool, org, maker, "SUBMITTED", &label).await;
        calculated_lines(&pool, org, run, people).await;
        fixtures::payroll_step(&pool, org, run, None).await;
        sqlx::raw_sql("VACUUM").execute(&pool).await.unwrap();
        let ctx = fixtures::ctx(&pool, org, approver, &["EXECUTIVE"], Some(EXPLAINED)).await;
        for uri in [
            "/api/v1/approvals?box=pending&source=payroll".to_owned(),
            format!("/api/v1/approvals/payroll_run:{run}"),
        ] {
            let cost = Cost::default();
            let (status, answer) = ctx
                .call("GET", &uri, None)
                .with_subscriber(cost.clone())
                .await;
            assert_eq!(status, StatusCode::OK, "{answer}");
            assert!(answer.to_string().contains(&run.to_string()), "{answer}");
            let nothing = format!("{people} people, {}m", people * 240);
            assert!(answer.to_string().contains(&nothing), "{answer}");
            costs.push(cost.so_far());
        }
    }
    let (few, many) = costs.split_at(2);
    for (few, many) in few.iter().zip(many) {
        assert_eq!(few.0, many.0, "statements: {costs:?}");
        // The large run stands in tables that hold the small one's people too.
        assert!(many.1 <= few.1 * 11.0, "rows: {costs:?}");
    }
}

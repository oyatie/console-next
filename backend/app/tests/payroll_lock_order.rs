// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Payroll beside the people it pays, through the real routes: while a calculation or an
//! approval is in progress, an HR change, a clock-in and the rejection of an exit still finish.
#[path = "support/approvals.rs"]
mod fixtures;
#[allow(dead_code)]
#[path = "../../test-support/org_change_fixtures.rs"]
mod grants;
#[path = "support/http.rs"]
mod http;
#[path = "../../crates/payroll/rest/tests/fixtures/pay_view.rs"]
mod pay_view;
#[path = "../../test-support/person_fixtures.rs"]
mod people;

use ::http::StatusCode;
use console_kernel_core::{OrgId, UserId};
use console_platform_test_support::overlap::overlap;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

/// A tenant's payroll operator and a second approver, who is an employee too.
struct Tenant {
    pool: PgPool,
    org: Uuid,
    maker: UserId,
    clerk: http::Ctx,
    checker: http::Ctx,
}

async fn tenant(pool: PgPool) -> Tenant {
    let (org, maker, checker) = fixtures::setup(&pool).await;
    for user in [maker, checker] {
        pay_view::grant_manage(&pool, OrgId::from_uuid(org), user, None).await;
    }
    let clerk = fixtures::ctx(&pool, org, maker, &["SUPER_ADMIN"], None).await;
    let checker = fixtures::ctx(&pool, org, checker, &["EXECUTIVE"], None).await;
    Tenant {
        pool,
        org,
        maker,
        clerk,
        checker,
    }
}

impl Tenant {
    async fn employee(&self, number: &str) -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO employees (org_id, company, name, employee_number, employment_status, \
               source_filename, source_sheet, source_row, source_key) \
             VALUES ($1, 'Synthetic Co.', 'Kim Synthetic', $2, 'ACTIVE', 'seed.xlsx', 'S1', 1, $2) \
             RETURNING id",
        )
        .bind(self.org)
        .bind(number)
        .fetch_one(&self.pool)
        .await
        .unwrap()
    }

    /// The company's people clock themselves in and out in the browser.
    async fn let_people_clock_themselves(&self) {
        sqlx::query(
            "INSERT INTO tenant_setting_overrides (org_id, key, value, effective_from, set_by, reason_code) \
             VALUES ($1, 'attendance.console_clock_out', 'true', now(), $2, 'TEST')",
        )
        .bind(self.org)
        .bind(self.maker.as_uuid())
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// Closes the attendance of the month from `first`, as an organization-wide close does.
    async fn close_month(&self, first: &str) {
        sqlx::query(
            "WITH locked AS (INSERT INTO period_locks (org_id, domain, period_start, period_end, reason, locked_by) \
               VALUES ($1, 'payroll', $2::date, ($2::date + interval '1 month' - interval '1 day')::date, 'close', $3) \
               RETURNING id) \
             INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id) \
             SELECT $1, $2::date, '{}'::jsonb, $3, id FROM locked",
        )
        .bind(self.org)
        .bind(first)
        .bind(self.maker.as_uuid())
        .execute(&self.pool)
        .await
        .unwrap();
    }

    async fn line(&self, run: Uuid, employee: Uuid) {
        sqlx::query(
            "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, \
               employee_display_name, employee_company, gross_pay_source_present, net_pay_source_present, \
               bank_account_registered, nts_tax_row_status, calculation_status) \
             VALUES ($1, $2, $3, 'seed', 'Kim Synthetic', 'Synthetic Co.', true, true, true, \
               'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW')",
        )
        .bind(self.org)
        .bind(run)
        .bind(employee)
        .execute(&self.pool)
        .await
        .unwrap();
    }

    /// A run on the closed November, and the person it pays.
    async fn run_on_a_closed_month(&self) -> (Uuid, Uuid) {
        let status = "ATTENDANCE_CLOSED";
        let maker = *self.maker.as_uuid();
        let run = fixtures::payroll_run(&self.pool, self.org, maker, status, "Beside").await;
        let paid = self.employee("E-1").await;
        self.line(run, paid).await;
        self.close_month("2026-11-01").await;
        (run, paid)
    }

    async fn upload(&self, run: Uuid, paid: Uuid) -> (StatusCode, Value) {
        let row = json!({"employee_id":paid,"source_ref":"VERIFIED","expected_revision":0,
            "payroll":{"monthly_gross_pay_won":3000000,"base_pay_won":3000000,
              "nts_tax_row":{"table_version":"verified","monthly_income_tax_won":74350,"local_income_tax_won":7430}}});
        let uri = format!("/api/v1/payroll/runs/{run}/wage-sources");
        let body = json!({"wage_sources":[row]});
        self.clerk.call("POST", &uri, Some(body)).await
    }

    async fn promote(&self, employee: Uuid) -> (StatusCode, Value) {
        let body = json!({"event_type":"PROMOTE","effective_date":http::today_kst(),
            "comment":"promotion","to_position":"Lead"});
        let uri = format!("/api/v1/employees/{employee}/lifecycle-events");
        self.clerk.call("POST", &uri, Some(body)).await
    }

    /// A transaction that holds what `statement` locks.
    async fn holding(&self, statement: &'static str) -> Transaction<'static, Postgres> {
        let mut held = self.pool.begin().await.unwrap();
        sqlx::raw_sql(statement)
            .execute(held.as_mut())
            .await
            .unwrap();
        held
    }
}

const RUNS: &str = "SELECT 1 FROM payroll_draft_runs FOR UPDATE";

fn ok((status, body): (StatusCode, Value)) {
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// The upload has its months and is yet to refer to the person's row, which the HR change locks
/// before it asks for the payroll key.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_hr_change_of_a_person_finishes_during_their_wage_upload(pool: PgPool) {
    let t = tenant(pool).await;
    let (run, paid) = t.run_on_a_closed_month().await;
    let row = t.holding(RUNS).await;
    let beside = overlap(&t.pool, row, t.upload(run, paid), t.promote(paid)).await;
    assert!(beside.overlapped);
    ok(beside.second);
    ok(beside.first);
    assert!(beside.meanwhile, "the HR change waited for the upload");
}

/// The calculation has done all its work and is yet to commit: only the run's detail, which it
/// answers with, still waits.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_clock_in_and_an_hr_change_finish_during_a_calculation(pool: PgPool) {
    let t = tenant(pool).await;
    let (run, paid) = t.run_on_a_closed_month().await;
    let other = t.employee("E-2").await;
    t.let_people_clock_themselves().await;
    let accounts = t
        .holding("LOCK TABLE employee_bank_accounts IN ACCESS EXCLUSIVE MODE")
        .await;
    let beside = async {
        let calculated: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_locks waits JOIN pg_locks wrote USING (pid) \
               WHERE NOT waits.granted AND waits.relation = 'employee_bank_accounts'::regclass \
                 AND wrote.mode = 'RowExclusiveLock' AND wrote.relation = 'payroll_run_exceptions'::regclass)",
        )
        .fetch_one(&t.pool)
        .await
        .unwrap();
        assert!(calculated, "the calculation waits at its last step");
        let punch = json!({"kind":"CLOCK_IN","idempotency_key":"beside"});
        let uri = "/api/v1/hr/attendance-records/me";
        let clocked_in = t.checker.call("POST", uri, Some(punch)).await;
        (clocked_in, t.promote(other).await)
    };
    let beside = overlap(&t.pool, accounts, t.upload(run, paid), beside).await;
    let (clocked_in, change) = beside.second;
    ok(clocked_in);
    ok(change);
    ok(beside.first);
    assert!(
        beside.meanwhile,
        "the clock-in or the HR change waited for the calculation"
    );
}

#[path = "payroll_lock_order/exit_settlement.rs"]
mod exit_settlement;
#[path = "payroll_lock_order/hr_change.rs"]
mod hr_change;

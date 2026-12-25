// SPDX-License-Identifier: LicenseRef-Proprietary
//! The approval of a leaver's final pay beside the rejection of the exit it settles.
use super::*;
use console_platform_db::period_lock::{PeriodLockDomain, lock_period_lock_key};

impl Tenant {
    /// Someone who left on 30 June with the exit confirmed, and the submitted run of their
    /// final pay.
    async fn exit(&self) -> (String, Uuid) {
        sqlx::query(
            "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) \
             VALUES ($1, 'approval.policy.exit', '\"route\"', $2, 'TEST')",
        )
        .bind(self.org)
        .bind(self.maker.as_uuid())
        .execute(&self.pool)
        .await
        .unwrap();
        let leaver = self.employee("E-3").await;
        let report = json!({"employee_id":leaver,"effective_exit_date":"2026-06-30",
            "site_manager_note":"resigned","exit_reason_code":"PERSONAL"});
        let (status, case) = self
            .clerk
            .call("POST", "/api/v1/hr/exit-cases", Some(report))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{case}");
        let case = case["id"].as_str().unwrap().to_owned();
        let second = http::add_user(&self.pool, self.org, &["SUPER_ADMIN"]).await;
        let second = fixtures::ctx(&self.pool, self.org, second, &["SUPER_ADMIN"], None).await;
        let signoffs = json!({"signoffs":{"privacy_notice_ack":true,"korean_labor_law_ack":true,
            "payroll_cutoff_ack":true,"retirement_settlement_ack":true}});
        let uri = format!("/api/v1/hr/exit-cases/{case}/confirm");
        ok(self.clerk.call("POST", &uri, Some(signoffs)).await);
        ok(second
            .call("POST", &uri, Some(json!({"hq_confirmation":true})))
            .await);
        let maker = *self.maker.as_uuid();
        let run = fixtures::payroll_run(&self.pool, self.org, maker, "SUBMITTED", "Final").await;
        self.line(run, leaver).await;
        // rls-arming: ok owner makes the run the final pay of this exit, with its statement.
        sqlx::query(
            "UPDATE payroll_draft_runs SET kind = 'EXIT_SETTLEMENT', attribution_month = '2026-06-01', \
               pay_date = '2026-07-01', period_start = '2026-06-30', period_end = '2026-06-30', \
               variable_period_start = '2026-06-30', variable_period_end = '2026-06-30' WHERE id = $1",
        )
        .bind(run)
        .execute(&self.pool)
        .await
        .unwrap();
        sqlx::query(
            "WITH evidence AS (INSERT INTO docs_evidence_objects (org_id, code, title, source_type, source_id, \
                 classification, admissibility_status, created_by, updated_by) \
               VALUES ($1, 'EV-SETTLEMENT', 'Reviewed settlement', 'external_document', 'settlement', 'CONFIDENTIAL', \
                 'ADMISSIBLE', $4, $4) RETURNING id) \
             INSERT INTO payroll_exit_payment_statements (org_id, case_id, component, run_id, \
               statement_evidence_id, destination_evidence_id, statement, verified_by) \
             SELECT $1, $2::uuid, 'FINAL_PAY', $3, id, id, '{}'::jsonb, $4 FROM evidence",
        )
        .bind(self.org)
        .bind(&case)
        .bind(run)
        .bind(maker)
        .execute(&self.pool)
        .await
        .unwrap();
        fixtures::payroll_step(&self.pool, self.org, run, None).await;
        (case, run)
    }

    async fn reject(&self, case: &str) -> (StatusCode, Value) {
        let uri = format!("/api/v1/hr/exit-cases/{case}/reject");
        self.clerk
            .call("POST", &uri, Some(json!({"reason":"still employed"})))
            .await
    }

    async fn approve(&self, run: Uuid) -> (StatusCode, Value) {
        let uri = format!("/api/v1/payroll/runs/{run}/decision");
        let version = fixtures::run_version(&self.pool, self.org, run).await;
        let seen = json!({"decision":"APPROVE", "expected_version":version});
        self.checker.call("POST", &uri, Some(seen)).await
    }
}

/// The approval read the exit after it was rejected.
fn refused((status, body): (StatusCode, Value)) {
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let message = body["error"]["message"].as_str().unwrap();
    assert!(
        message.contains("exit component or verified statement changed"),
        "{body}"
    );
}

/// The month the leaver's last day is in is closed. The approval of their final pay reads no
/// attendance, so it keeps nothing the rejection needs.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exit_is_rejected_during_the_approval_of_its_settlement(pool: PgPool) {
    let t = tenant(pool).await;
    let (case, run) = t.exit().await;
    t.close_month("2026-06-01").await;
    let row = t.holding(RUNS).await;
    let beside = overlap(&t.pool, row, t.approve(run), t.reject(&case)).await;
    assert!(beside.overlapped);
    ok(beside.second);
    refused(beside.first);
    assert!(beside.meanwhile, "the rejection waited for the approval");
}

/// A rejection in progress has the exit's row and is yet to delete the severance figures.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settlement_approval_during_the_rejection_of_its_exit_waits_and_is_refused(pool: PgPool) {
    let t = tenant(pool).await;
    let (case, run) = t.exit().await;
    let mut key = t.pool.begin().await.unwrap();
    lock_period_lock_key(&mut key, PeriodLockDomain::Payroll, t.org)
        .await
        .unwrap();
    let beside = overlap(&t.pool, key, t.reject(&case), t.approve(run)).await;
    assert!(beside.overlapped);
    ok(beside.first);
    refused(beside.second);
    assert!(!beside.meanwhile);
}

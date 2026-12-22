// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run waiting for approval when its month is reopened and locked again cannot be approved on
//! the attendance it read. Whoever manages it, its submitter included, withdraws it to
//! calculation review, calculates it on the new close and submits it again, so a run whose only
//! decider is its submitter is never stuck. A run whose attendance has not changed is not
//! withdrawn this way.
use super::*;
use console_payroll_adapter_postgres::approval_steps::{
    PayrollStepDecisionInput, decide_as_sole_holder_in_tx,
};

/// The submitter approves alone, as the only holder, on a recorded sole-holder exception.
async fn approve_alone(pool: &PgPool, w: &ReopenedMonth) -> Result<(), String> {
    let exception: Uuid = sqlx::query_scalar(
        "INSERT INTO governed_exceptions (org_id,rule_code,risk,subject_type,subject_id,reason_code,fingerprint, \
           settings_snapshot,requested_by,step_up_assertion_id,status,fallback_kind,review_due_at,expires_at,consumed_at) \
         VALUES ($1,'PAYROLL_RUN_SOLE_HOLDER','HIGH','PAYROLL_RUN',$2,'SOLE_HOLDER',repeat('a',64),'{}'::jsonb,$3, \
           gen_random_uuid(),'RECORDED','SOLE_HOLDER',now()+interval '30 days',now()+interval '14 days',now()) RETURNING id",
    )
    .bind(*w.org.as_uuid())
    .bind(w.run)
    .bind(*w.submitter.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    let mut tx = org_tx(&w.rt, w.org).await;
    let input = PayrollStepDecisionInput {
        run_id: w.run,
        actor: *w.submitter.as_uuid(),
        decision: "APPROVE",
        reason_code: None,
        comment: None,
        expected_step_id: None,
        expected_version: None,
        verify: None,
        step_up_verified: true,
    };
    decide_as_sole_holder_in_tx(&mut tx, input, exception)
        .await
        .map_err(|e| format!("{e:?}"))?;
    tx.commit().await.unwrap();
    Ok(())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_waiting_for_approval_on_changed_attendance_is_withdrawn_and_submitted_again(
    pool: PgPool,
) {
    let w = closed_june(&pool).await;
    let (status, closed) = w
        .post(&w.token, "close-attendance", Some(json!({"attest": true})))
        .await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    w.read_the_close(&pool).await;
    let (status, calculated) = w.post(&w.token, "calculate", None).await;
    assert_eq!(status, StatusCode::OK, "{calculated}");
    w.confirm().await;
    let (status, submitted) = w.post(&w.token, "submit", None).await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    let (status, kept) = w.post(&w.token, "withdraw", None).await;
    assert_eq!(status, StatusCode::CONFLICT, "{kept}");

    let relock_at = OffsetDateTime::now_utc() + Duration::seconds(2);
    reopen(&pool, &w, relock_at).await;
    w.relock(&pool, relock_at).await;
    let refused = approve_alone(&pool, &w).await;
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.contains("attendance_changed")),
        "{refused:?}"
    );
    let path = format!("/api/v1/payroll/runs/{}", w.run);
    let (status, waiting) = send(&w.rt, &w.keys, "GET", &path, &w.token, None).await;
    assert_eq!(status, StatusCode::OK, "{waiting}");
    let (status, withdrawn) = w.post(&w.token, "withdraw", None).await;
    assert_eq!(status, StatusCode::OK, "{withdrawn}");
    assert_eq!(withdrawn["run"]["status"], "CALCULATED");
    assert_eq!(
        (&submitted["can_withdraw"], &waiting["can_withdraw"]),
        (&json!(false), &json!(true))
    );

    let (status, recalculated) = w.post(&w.token, "calculate", None).await;
    assert_eq!(status, StatusCode::OK, "{recalculated}");
    w.confirm().await;
    let (status, submitted) = w.post(&w.token, "submit", None).await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    approve_alone(&pool, &w).await.unwrap();
    let status: String = sqlx::query_scalar("SELECT status FROM payroll_draft_runs WHERE id = $1")
        .bind(w.run)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "APPROVED");
}

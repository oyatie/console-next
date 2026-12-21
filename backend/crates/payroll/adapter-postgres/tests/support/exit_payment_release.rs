// SPDX-License-Identifier: LicenseRef-Proprietary
//! A final-pay run's release: the authority that decides it and the file attested paid.
use super::*;
use serde_json::json;

async fn attest(
    f: &Fixture,
    run: Uuid,
    status: &'static str,
) -> Result<lifecycle::Disbursement, console_payroll_adapter_postgres::PgPayrollError> {
    let reviewer = *f.reviewer.as_uuid();
    with_org_conn(&f.runtime, f.org, move |tx| {
        Box::pin(async move {
            Ok(lifecycle::attest_disbursement_in_tx(
                tx,
                run,
                reviewer,
                status,
                Some("bank refused"),
            )
            .await?)
        })
    })
    .await
}

/// Final pay approved, scheduled and submitted to the bank, whose file then loses the
/// person's bank account attestation.
async fn submitted_then_changed(pool: &PgPool, slug: &str) -> (Fixture, Uuid) {
    let f = leaver(pool, slug, None).await;
    let (run, _) = submit_final_pay(&f, 4900).await.unwrap();
    let reviewer = *f.reviewer.as_uuid();
    with_org_conn::<_, _, console_payroll_adapter_postgres::PgPayrollError>(
        &f.runtime,
        f.org,
        move |tx| {
            Box::pin(async move {
                lifecycle::decide_run_in_tx(tx, run, reviewer, "APPROVE", None).await?;
                lifecycle::schedule_disbursement_in_tx(tx, run, datetime!(2026-11-04 01:00 UTC))
                    .await?;
                Ok(())
            })
        },
    )
    .await
    .unwrap();
    attest(&f, run, "SUBMITTED_TO_BANK").await.unwrap();
    account(pool, run, false).await;
    (f, run)
}

async fn account(pool: &PgPool, run: Uuid, registered: bool) {
    // rls-arming: ok owner changes the bank attestation behind the submitted file.
    sqlx::query("UPDATE payroll_draft_lines SET bank_account_registered = $2 WHERE run_id = $1")
        .bind(run)
        .bind(registered)
        .execute(pool)
        .await
        .unwrap();
}

async fn recorded(pool: &PgPool, run: Uuid) -> (Option<serde_json::Value>, Option<i64>) {
    sqlx::query_as(
        "SELECT submitted_transfer, outstanding_won FROM payroll_disbursements WHERE run_id = $1",
    )
    .bind(run)
    .fetch_one(pool)
    .await
    .unwrap()
}

/// PAID attests the file that went to the bank: when the file changes after submission (a
/// line loses its bank account attestation), PAID is refused until the current file is
/// submitted; the attested file records what it left unpaid.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn paid_attests_only_the_transfer_file_submitted_to_the_bank(pool: PgPool) {
    let (f, run) = submitted_then_changed(&pool, "exit-paid-file").await;
    assert!(
        attest(&f, run, "PAID").await.is_err(),
        "the file changed after submission"
    );
    account(&pool, run, true).await;
    attest(&f, run, "PAID").await.unwrap();
    let (file, outstanding) = recorded(&pool, run).await;
    assert_eq!(
        file.map(|file| file[0]["net_pay_won"].clone()),
        Some(json!(4900))
    );
    assert_eq!(outstanding, Some(0));
}

/// The way back from a changed file: the submission is attested FAILED, rescheduled and the
/// current file submitted, which is then attested paid, recording the net it left unpaid.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_changed_file_is_failed_rescheduled_and_resubmitted_before_paid(pool: PgPool) {
    let (f, run) = submitted_then_changed(&pool, "exit-resubmit").await;
    assert!(attest(&f, run, "PAID").await.is_err());
    for status in ["FAILED", "SCHEDULED", "SUBMITTED_TO_BANK", "PAID"] {
        attest(&f, run, status).await.unwrap();
    }
    let (file, outstanding) = recorded(&pool, run).await;
    assert_eq!(file, Some(json!([])), "the resubmitted file pays nobody");
    assert_eq!(
        outstanding,
        Some(4900),
        "the unpaid net is recorded, not counted as paid"
    );
}

/// A scoped approver decides a run only while every line of it is within their reach: once
/// the person is placed in another legal entity's workplace, the write refuses them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_scoped_approver_decides_only_while_every_line_is_in_reach(pool: PgPool) {
    let site = Uuid::new_v4();
    let f = leaver(&pool, "exit-reach", Some(site)).await;
    let approver = seed_active_user(&pool, *f.org.as_uuid(), "MEMBER", "entity-approver").await;
    pay_access::grant_manage(&pool, f.org, approver, Some(f.entity)).await;
    let (run, _) = submit_final_pay(&f, 4900).await.unwrap();
    let decides =
        || {
            let runtime = f.runtime.clone();
            async move {
                with_org_conn::<_, bool, console_payroll_adapter_postgres::PgPayrollError>(
                    &runtime,
                    f.org,
                    move |tx| {
                        Box::pin(async move {
                            Ok(console_payroll_adapter_postgres::approval_steps::decides_run_in_tx(
                        tx,
                        *f.org.as_uuid(),
                        run,
                        *approver.as_uuid(),
                    )
                    .await?)
                        })
                    },
                )
                .await
                .unwrap()
            }
        };
    assert!(decides().await);
    let (other, other_site) = (entity(&pool, f.org).await, Uuid::new_v4());
    sqlx::query("INSERT INTO workplaces(org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES($1,$2,$3,true,'MIGRATION')")
        .bind(f.org.as_uuid()).bind(other_site).bind(other).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO employment_assignments(org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,actor_id,command_id) VALUES($1,$2,$3,$4,'2026-12-01','HIRE',$5,gen_random_uuid())")
        .bind(f.org.as_uuid()).bind(f.employee).bind(other).bind(other_site).bind(f.verifier.as_uuid()).execute(&pool).await.unwrap();
    assert!(!decides().await);
}

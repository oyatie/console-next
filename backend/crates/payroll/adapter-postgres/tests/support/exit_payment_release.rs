// SPDX-License-Identifier: LicenseRef-Proprietary
//! A final-pay run's release: the authority that decides it and the file attested paid.
use super::*;
use serde_json::json;

/// PAID attests the file that went to the bank: when the file changes after submission (a
/// line loses its bank account attestation), PAID is refused until the current file is
/// submitted; the attested file records what it left unpaid.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn paid_attests_only_the_transfer_file_submitted_to_the_bank(pool: PgPool) {
    let f = leaver(&pool, "exit-paid-file", None).await;
    let (run, _) = submit_final_pay(&f, 4900).await.unwrap();
    let reviewer = *f.reviewer.as_uuid();
    let attest = |status: &'static str| {
        let runtime = f.runtime.clone();
        async move {
            with_org_conn::<_, _, console_payroll_adapter_postgres::PgPayrollError>(
                &runtime,
                f.org,
                move |tx| {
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
                },
            )
            .await
        }
    };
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
    attest("SUBMITTED_TO_BANK").await.unwrap();
    let account = |registered: bool| {
        let pool = pool.clone();
        async move {
            // rls-arming: ok owner changes the bank attestation behind the submitted file.
            sqlx::query(
                "UPDATE payroll_draft_lines SET bank_account_registered = $2 WHERE run_id = $1",
            )
            .bind(run)
            .bind(registered)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    account(false).await;
    assert!(
        attest("PAID").await.is_err(),
        "the file changed after submission"
    );
    account(true).await;
    attest("PAID").await.unwrap();
    let recorded: (Option<serde_json::Value>, Option<i64>) = sqlx::query_as(
        "SELECT submitted_transfer, outstanding_won FROM payroll_disbursements WHERE run_id = $1",
    )
    .bind(run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        recorded.0.map(|file| file[0]["net_pay_won"].clone()),
        Some(json!(4900))
    );
    assert_eq!(recorded.1, Some(0));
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

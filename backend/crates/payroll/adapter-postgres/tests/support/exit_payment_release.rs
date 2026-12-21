// SPDX-License-Identifier: LicenseRef-Proprietary
//! A final-pay run's release: the authority that decides it and the file attested paid.
use super::*;
use console_payroll_adapter_postgres::{PgPayrollError, exports};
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

/// Final pay approved and scheduled for the bank.
async fn scheduled(pool: &PgPool, slug: &str) -> (Fixture, Uuid) {
    let f = leaver(pool, slug, None).await;
    let (run, _) = submit_final_pay(&f, 4900).await.unwrap();
    let reviewer = *f.reviewer.as_uuid();
    with_org_conn::<_, _, PgPayrollError>(&f.runtime, f.org, move |tx| {
        Box::pin(async move {
            lifecycle::decide_run_in_tx(tx, run, reviewer, "APPROVE", None).await?;
            lifecycle::schedule_disbursement_in_tx(tx, run, datetime!(2026-11-04 01:00 UTC))
                .await?;
            Ok(())
        })
    })
    .await
    .unwrap();
    (f, run)
}

/// The bank transfer CSV downloaded for the bank: what the export handler records.
async fn download(f: &Fixture, run: Uuid) {
    with_org_conn::<_, _, PgPayrollError>(&f.runtime, f.org, move |tx| {
        Box::pin(async move {
            let batch = exports::load_bank_transfer_batch_in_tx(tx, run).await?;
            Ok(exports::record_bank_transfer_file_in_tx(tx, &batch).await?)
        })
    })
    .await
    .unwrap();
}

/// Final pay submitted to the bank, whose file then loses the person's salary account.
async fn submitted_then_changed(pool: &PgPool, slug: &str) -> (Fixture, Uuid) {
    let (f, run) = scheduled(pool, slug).await;
    attest(&f, run, "SUBMITTED_TO_BANK").await.unwrap();
    account(pool, run, false).await;
    (f, run)
}

/// Put the run's people's salary accounts on file, confirmed, or take them off: the sealed
/// store is what the transfer file reads.
async fn account(pool: &PgPool, run: Uuid, on_file: bool) {
    // rls-arming: ok owner changes the salary accounts behind the submitted file.
    let sql = if on_file {
        "INSERT INTO employee_bank_accounts (org_id, employee_id, bank_code, bank_name, account_last4, \
           holder_name, ciphertext, nonce, dek_wrapped, dek_nonce, key_version, alg_id, kek_id, msg_id, \
           commitment_tag, source, recorded_by, confirmed_by, confirmed_at) \
         SELECT l.org_id, l.employee_id, '088', 'Synthetic Bank', '6789', 'Kim Synthetic', \
                decode(repeat('ab', 32), 'hex'), decode(repeat('01', 12), 'hex'), \
                decode(repeat('02', 40), 'hex'), ''::bytea, 3, 'aws-esdk-v2-aes256-gcm-hkdf-sha256-kwp', \
                'test-kek', decode(repeat('03', 32), 'hex'), decode(repeat('04', 32), 'hex'), 'HR', \
                u.id, u.id, now() \
           FROM payroll_draft_lines l \
           CROSS JOIN LATERAL (SELECT id FROM users WHERE org_id = l.org_id ORDER BY id LIMIT 1) u \
          WHERE l.run_id = $1 AND l.employee_id IS NOT NULL ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM employee_bank_accounts b USING payroll_draft_lines l \
          WHERE l.run_id = $1 AND b.org_id = l.org_id AND b.employee_id = l.employee_id"
    };
    sqlx::query(sql).bind(run).execute(pool).await.unwrap();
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

/// The file that reaches the bank is the one downloaded for it. A submission records that
/// file, not the file worked out again, so pay that changed after the download is never
/// attested paid; the refusal names the mismatch and advises nothing. The run detail shows
/// whom the file leaves unpaid before anyone attests it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn paid_attests_the_transfer_file_downloaded_for_the_bank(pool: PgPool) {
    let (f, run) = scheduled(&pool, "exit-paid-file").await;
    download(&f, run).await;
    account(&pool, run, false).await;
    let unpaid = with_org_conn::<_, _, PgPayrollError>(&f.runtime, f.org, move |tx| {
        Box::pin(async move {
            let detail =
                console_payroll_adapter_postgres::get_run_in_tx(tx, run, None, None).await?;
            Ok(detail.and_then(|d| d.bank_transfer))
        })
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        (unpaid.outstanding_won, unpaid.unpaid[0].reason),
        (4900, "MISSING_BANK_ACCOUNT")
    );
    attest(&f, run, "SUBMITTED_TO_BANK").await.unwrap();
    let PgPayrollError::Domain(refused) = attest(&f, run, "PAID").await.unwrap_err() else {
        panic!("a domain refusal");
    };
    assert_eq!(
        refused.code,
        Some("bank_transfer_file_changed"),
        "{refused:?}"
    );
    assert!(!refused.message.contains("FAILED") && !refused.message.contains("submit the"));
    account(&pool, run, true).await;
    attest(&f, run, "PAID").await.unwrap();
    let (file, outstanding) = recorded(&pool, run).await;
    assert_eq!(
        file.map(|file| file[0]["net_pay_won"].clone()),
        Some(json!(4900))
    );
    assert_eq!(outstanding, Some(0));
}

/// A file the bank refused: the submission is attested FAILED, rescheduled, and the current
/// file downloaded and submitted, which is then attested paid, recording the net it left
/// unpaid. That person's payslip is held: it never states pay the bank file did not make.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_refused_file_is_rescheduled_and_resubmitted_and_its_unpaid_payslip_held(pool: PgPool) {
    let (f, run) = submitted_then_changed(&pool, "exit-resubmit").await;
    assert!(attest(&f, run, "PAID").await.is_err());
    for status in ["FAILED", "SCHEDULED"] {
        attest(&f, run, status).await.unwrap();
    }
    download(&f, run).await;
    for status in ["SUBMITTED_TO_BANK", "PAID"] {
        attest(&f, run, status).await.unwrap();
    }
    let (file, outstanding) = recorded(&pool, run).await;
    assert_eq!(file, Some(json!([])), "the resubmitted file pays nobody");
    assert_eq!(
        outstanding,
        Some(4900),
        "the unpaid net is recorded, not counted as paid"
    );
    let held = with_org_conn::<_, _, PgPayrollError>(&f.runtime, f.org, move |tx| {
        Box::pin(async move { Ok(lifecycle::unpaid_payslip_recipients_in_tx(tx, run).await?) })
    })
    .await
    .unwrap();
    assert_eq!(held.len(), 1, "{held:?}");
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

/// Final pay is submitted after the last day. A named approver scoped to the
/// legal entity the person left keeps the step, so the run gets its route.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn final_pay_after_the_last_day_keeps_a_named_entity_approver(pool: PgPool) {
    let site = Uuid::new_v4();
    let f = leaver(&pool, "exit-named", Some(site)).await;
    let approver = seed_active_user(&pool, *f.org.as_uuid(), "MEMBER", "entity-approver").await;
    pay_access::grant_manage(&pool, f.org, approver, Some(f.entity)).await;
    // rls-arming: ok owner saves the policy before the runtime submit.
    let policy: Uuid = sqlx::query_scalar("INSERT INTO approval_policies (org_id, doc_class, version, created_by) VALUES ($1, 'payroll_run', 1, $2) RETURNING id")
        .bind(f.org.as_uuid()).bind(f.verifier.as_uuid()).fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO approval_policy_steps (org_id, policy_id, step_order, resolver_kind, user_id) VALUES ($1, $2, 1, 'NAMED_USER', $3)")
        .bind(f.org.as_uuid()).bind(policy).bind(approver.as_uuid()).execute(&pool).await.unwrap();
    let (run, created) = submit_final_pay(&f, 4900).await.unwrap();
    assert!(created);
    let placed: (Option<Uuid>, Option<Uuid>, Option<Uuid>) = sqlx::query_as(
        "SELECT l.legal_entity_id, l.workplace_id, s.assigned_user_id FROM payroll_draft_lines l \
         JOIN payroll_run_approval_steps s ON s.run_id = l.run_id WHERE l.run_id = $1",
    )
    .bind(run)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        placed,
        (Some(f.entity), Some(site), Some(*approver.as_uuid()))
    );
}

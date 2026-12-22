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
            Ok(exports::record_bank_transfer_file_in_tx(tx, &batch, false).await?)
        })
    })
    .await
    .unwrap();
}

/// Final pay downloaded and submitted to the bank, whose file then loses the person's salary
/// account.
async fn submitted_then_changed(pool: &PgPool, slug: &str) -> (Fixture, Uuid) {
    let (f, run) = scheduled(pool, slug).await;
    download(&f, run).await;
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

/// The file that reaches the bank is the one downloaded for it. A submission records that file,
/// and PAID attests it: each line it paid must still carry the net it paid. Whom the file paid is
/// not judged again from the accounts as they stand at PAID: an account removed after the
/// submission leaves the payment made, though the run detail counts the person as having none.
/// The refusal names the mismatch and advises nothing.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn paid_attests_the_transfer_file_downloaded_for_the_bank(pool: PgPool) {
    let (f, run) = submitted_then_changed(&pool, "exit-paid-file").await;
    let detail = with_org_conn::<_, _, PgPayrollError>(&f.runtime, f.org, move |tx| {
        Box::pin(async move {
            console_payroll_adapter_postgres::get_run_in_tx(tx, run, None, None).await
        })
    })
    .await
    .unwrap()
    .unwrap();
    let unpaid = detail.bank_transfer.unwrap();
    assert_eq!(
        (
            detail.missing_bank_account_count,
            unpaid.outstanding_won,
            unpaid.unpaid[0].reason
        ),
        (1, 4900, "MISSING_BANK_ACCOUNT")
    );
    // rls-arming: ok owner makes the submitted file's net differ from the line's.
    let submitted_net = async |net: i64| {
        sqlx::query(
            "UPDATE payroll_disbursements \
                SET submitted_transfer = jsonb_set(submitted_transfer, '{0,net_pay_won}', to_jsonb($2::bigint)) \
              WHERE run_id = $1",
        )
        .bind(run)
        .bind(net)
        .execute(&pool)
        .await
        .unwrap();
    };
    submitted_net(4800).await;
    let PgPayrollError::Domain(refused) = attest(&f, run, "PAID").await.unwrap_err() else {
        panic!("a domain refusal");
    };
    assert_eq!(
        refused.code,
        Some("bank_transfer_file_changed"),
        "{refused:?}"
    );
    assert!(!refused.message.contains("FAILED") && !refused.message.contains("submit the"));
    submitted_net(4900).await;
    attest(&f, run, "PAID").await.unwrap();
    let (file, outstanding) = recorded(&pool, run).await;
    assert_eq!(
        file.map(|file| file[0]["net_pay_won"].clone()),
        Some(json!(4900))
    );
    assert_eq!(outstanding, Some(0), "the file paid the net it carried");
}

/// A file the bank refused: the submission is attested FAILED, rescheduled, and the current
/// file downloaded and submitted, which is then attested paid, recording the net it left
/// unpaid. That person's payslip is held: it never states pay the bank file did not make.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_refused_file_is_rescheduled_and_resubmitted_and_its_unpaid_payslip_held(pool: PgPool) {
    let (f, run) = submitted_then_changed(&pool, "exit-resubmit").await;
    attest(&f, run, "FAILED").await.unwrap();
    // rls-arming: ok owner reads the file recorded for the bank.
    let downloaded: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT bank_transfer_file FROM payroll_draft_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        downloaded, None,
        "the refused file is no longer the one to attest"
    );
    attest(&f, run, "SCHEDULED").await.unwrap();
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
    // The file paid nobody, so the leaver's final pay is still owed: PAID observes nothing.
    let x6: String = sqlx::query_scalar(
        "SELECT status FROM lifecycle_case_items WHERE case_id = $1 AND item_key = 'X6'",
    )
    .bind(f.case)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(x6, "OPEN");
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

/// The file a final-pay run would write, as its batch lists it.
async fn batch(f: &Fixture, run: Uuid) -> exports::BankTransferBatch {
    with_org_conn::<_, _, PgPayrollError>(&f.runtime, f.org, move |tx| {
        Box::pin(async move { Ok(exports::load_bank_transfer_batch_in_tx(tx, run).await?) })
    })
    .await
    .unwrap()
}

/// A leaver often cannot sign in to confirm their account, so the destination HR reviewed for
/// the settlement confirms the account on file then, and only one another person entered: the
/// person who verifies the settlement cannot vouch for an account they entered, nor for one no
/// person stands behind. The review names the account it saw, so a replacement, a report by the
/// employee, or a destination no longer reviewed confirms nothing; with no account on file the
/// review alone pays nobody, as the file needs the number.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_reviewed_destination_confirms_only_an_account_another_person_entered(pool: PgPool) {
    let (f, run) = scheduled(&pool, "exit-reviewed").await;
    // rls-arming: ok owner changes the leaver's account or the review of their destination.
    let set = async |sql: &'static str, value: String| {
        sqlx::query(sql)
            .bind(f.org.as_uuid())
            .bind(f.employee)
            .bind(value)
            .execute(&pool)
            .await
            .unwrap();
    };
    let excluded = async || {
        let held = batch(&f, run).await;
        assert_eq!(held.transfer_count, 0, "{:?}", held.excluded);
        held.excluded[0].reason
    };
    let paid = async || {
        let paid = batch(&f, run).await;
        assert_eq!(
            (paid.transfer_count, paid.excluded_count),
            (1, 0),
            "{:?}",
            paid.excluded
        );
    };
    let (recorder, account, last4, review) = (
        "UPDATE employee_bank_accounts SET recorded_by = $3::uuid, confirmed_by = NULL, \
           confirmed_at = NULL WHERE org_id = $1 AND employee_id = $2",
        "UPDATE employee_bank_accounts SET recorded_at = recorded_at + $3::interval \
          WHERE org_id = $1 AND employee_id = $2",
        "UPDATE employee_bank_accounts SET account_last4 = $3 WHERE org_id = $1 AND employee_id = $2",
        "UPDATE docs_evidence_objects SET admissibility_status = $3 WHERE org_id = $1 AND id IN \
           (SELECT s.destination_evidence_id FROM payroll_exit_payment_statements s \
              JOIN employee_exit_cases x ON x.org_id = s.org_id AND x.id = s.case_id \
             WHERE s.org_id = $1 AND x.employee_id = $2)",
    );
    // The verifier entered the account: their own review does not confirm it.
    set(recorder, f.verifier.as_uuid().to_string()).await;
    assert_eq!(excluded().await, "UNCONFIRMED_BANK_ACCOUNT");
    // Nor does it confirm an account entered from a login no person stands behind.
    let unbound = seed_active_user(&pool, *f.org.as_uuid(), "MEMBER", "exit-unbound").await;
    set(recorder, unbound.as_uuid().to_string()).await;
    assert_eq!(excluded().await, "UNCONFIRMED_BANK_ACCOUNT");
    // Entered by another person, the reviewed destination confirms it.
    set(recorder, f.reviewer.as_uuid().to_string()).await;
    paid().await;
    // An account replaced since the review is not the one reviewed: by its time or its digits.
    set(account, "2 days".into()).await;
    assert_eq!(excluded().await, "UNCONFIRMED_BANK_ACCOUNT");
    set(account, "-2 days".into()).await;
    set(last4, "4321".into()).await;
    assert_eq!(excluded().await, "UNCONFIRMED_BANK_ACCOUNT");
    set(last4, "6789".into()).await;
    paid().await;
    // Nor one the employee reported as a change they did not make: no file pays that.
    let reported = "UPDATE employee_bank_accounts SET reported_at = CASE WHEN $3 = 'yes' THEN now() END \
                      WHERE org_id = $1 AND employee_id = $2";
    set(reported, "yes".into()).await;
    assert_eq!(excluded().await, "REPORTED_BANK_ACCOUNT");
    set(reported, "no".into()).await;
    // A destination no longer reviewed confirms nothing.
    set(review, "REVIEW_NEEDED".into()).await;
    assert_eq!(excluded().await, "UNCONFIRMED_BANK_ACCOUNT");
    // With no account on file the review alone pays nobody: the file needs the number.
    set(review, "ADMISSIBLE".into()).await;
    set(
        "DELETE FROM employee_bank_accounts WHERE org_id = $1 AND employee_id = $2 AND $3 <> ''",
        "gone".into(),
    )
    .await;
    assert_eq!(excluded().await, "MISSING_BANK_ACCOUNT");
}

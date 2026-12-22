// SPDX-License-Identifier: LicenseRef-Proprietary
//! The bank file downloaded after the bank refused the one before it.
use super::*;

/// The run's disbursement attested through `statuses` in turn, as the attest endpoint does.
async fn attest(h: &Harness, run: uuid::Uuid, by: console_kernel_core::UserId, statuses: &[&str]) {
    let mut tx = h.pool.begin().await.unwrap();
    for status in statuses {
        console_payroll_adapter_postgres::lifecycle::attest_disbursement_in_tx(
            &mut tx,
            run,
            *by.as_uuid(),
            status,
            Some("bank refused"),
        )
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
}

/// A bank refusal frees only the file it refused: the next download replaces that one without
/// asking, whether or not the run was scheduled again, and may be on its way to the bank. One that
/// would pay differently is then refused until asked to replace it, even where the file downloaded
/// after the refusal pays what the refused one did.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_refusal_frees_only_the_refused_file_for_the_next_download(pool: PgPool) {
    let h = Harness::new(pool, "bank-refused").await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let app = h
        .app_with_vault(
            &["payroll-exports"],
            Some(std::sync::Arc::new(harness::SyntheticAccounts)),
        )
        .await;
    let token = h.token(exporter).await;
    for (rescheduled, changed) in [(true, true), (true, false), (false, true), (false, false)] {
        let (run, employee) = h.run_with_line("DISBURSEMENT_SCHEDULED", exporter).await;
        h.account_on_file(employee, exporter, true).await;
        calculate(&h, run, 2_000_000).await;
        // rls-arming: ok owner schedules the disbursement before requests use console_rt.
        sqlx::query("INSERT INTO payroll_disbursements (org_id, run_id, scheduled_at) VALUES ($1, $2, now())")
            .bind(h.org.as_uuid())
            .bind(run)
            .execute(&h.pool)
            .await
            .unwrap();
        let csv = format!("{}&format=csv", bank(run));
        assert_eq!(download(&app, &token, &csv).await.0, StatusCode::OK);
        attest(&h, run, exporter, &["SUBMITTED_TO_BANK", "FAILED"]).await;
        if rescheduled {
            attest(&h, run, exporter, &["SCHEDULED"]).await;
        }
        if changed {
            re_entered(&h, employee).await;
        }
        let case = format!("rescheduled {rescheduled}, changed {changed}");
        assert_eq!(
            download(&app, &token, &csv).await.0,
            StatusCode::OK,
            "{case}: the file after the refusal"
        );
        re_entered(&h, employee).await;
        let (status, body) = call(&app, &token, "GET", &csv, None).await;
        assert_eq!(
            (status, body["error"]["code"].as_str()),
            (StatusCode::CONFLICT, Some("bank_transfer_file_recorded")),
            "{case}: {body}"
        );
        if !rescheduled {
            attest(&h, run, exporter, &["SCHEDULED"]).await;
        }
        // The bank refuses the second file too: the next download replaces it as the first.
        attest(&h, run, exporter, &["SUBMITTED_TO_BANK", "FAILED"]).await;
        assert_eq!(
            download(&app, &token, &csv).await.0,
            StatusCode::OK,
            "{case}"
        );
    }
}

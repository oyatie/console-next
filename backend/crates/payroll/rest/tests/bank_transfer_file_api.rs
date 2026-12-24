// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! The bank file a run's submission attests: one file per submission, a marked copy only of the
//! file with the bank, a digest of its lines and never of its numbers, and a download that waits
//! for a submission or an account write in progress.

#[path = "support/bank_file.rs"]
mod bank_file;
#[path = "support/toggled_harness.rs"]
mod harness;
#[path = "fixtures/pay_view.rs"]
mod pay_view;
#[path = "support/bank_transfer_refused.rs"]
mod refused;

use bank_file::{bank, calculate, download, last_export, question_emptied};
use harness::{Harness, call};
use http::StatusCode;
use sqlx::PgPool;

/// Whether a statement of this database comes to wait on a lock within a few seconds.
// rls-arming: ok owner watches the server's activity.
async fn comes_to_wait(pool: &PgPool) -> bool {
    for _ in 0..100 {
        let waiting: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM pg_stat_activity \
              WHERE datname = current_database() AND wait_event_type = 'Lock'",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting > 0 {
            return true;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    false
}

/// The employee's account entered again as a new version, confirmed as before.
// rls-arming: ok owner re-enters the account behind the downloads.
async fn re_entered(h: &Harness, employee: uuid::Uuid) {
    sqlx::query(
        "UPDATE employee_bank_accounts SET recorded_at = recorded_at + interval '1 second' \
          WHERE employee_id = $1",
    )
    .bind(employee)
    .execute(&h.pool)
    .await
    .unwrap();
}

/// Once a file went to the bank, another download is refused: a second file could pay twice. A
/// copy marked as a duplicate is served for reference and leaves the recorded file alone.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_file_already_submitted_to_the_bank_is_not_downloaded_again(pool: PgPool) {
    let h = Harness::new(pool, "bank-resubmit").await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (run, employee) = h.run_with_line("DISBURSEMENT_SCHEDULED", exporter).await;
    h.account_on_file(employee, exporter, true).await;
    calculate(&h, run, 2_000_000).await;
    // rls-arming: ok owner records the bank submission before requests use console_rt.
    sqlx::query(
        "INSERT INTO payroll_disbursements (org_id, run_id, scheduled_at, status, attested_by, attested_at, submitted_transfer) \
         SELECT $1, $2, now(), 'SUBMITTED_TO_BANK', $3, now(), \
                jsonb_agg(jsonb_build_object('line_id', l.id, 'net_pay_won', 2000000)) \
           FROM payroll_draft_lines l WHERE l.run_id = $2",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .bind(exporter.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
    let app = h
        .app_with_vault(
            &["payroll-exports"],
            Some(std::sync::Arc::new(harness::SyntheticAccounts)),
        )
        .await;
    let token = h.token(exporter).await;
    let (status, body) = call(
        &app,
        &token,
        "GET",
        &format!("{}&format=csv", bank(run)),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    assert_eq!(
        body["error"]["code"], "bank_transfer_already_submitted",
        "{body}"
    );
    let duplicate = format!("{}&format=csv&duplicate=true", bank(run));
    assert_eq!(
        call(&app, &token, "GET", &duplicate, None).await.0,
        StatusCode::OK
    );
    let recorded: Option<serde_json::Value> =
        sqlx::query_scalar("SELECT bank_transfer_file FROM payroll_draft_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&h.pool)
            .await
            .unwrap();
    assert_eq!(
        recorded, None,
        "a duplicate is not the file that went to the bank"
    );
}

/// The file downloaded is the one the bank submission attests, and it carries a digest of its lines
/// in the audit, never of the numbers. A second download that would pay differently is refused
/// until it is asked to replace the first, which then never reached the bank.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_different_second_file_replaces_the_first_only_when_asked(pool: PgPool) {
    let h = Harness::new(pool, "bank-redownload").await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (run, employee) = h.run_with_line("APPROVED", exporter).await;
    h.account_on_file(employee, exporter, true).await;
    calculate(&h, run, 2_000_000).await;
    let app = h
        .app_with_vault(
            &["payroll-exports"],
            Some(std::sync::Arc::new(harness::SyntheticAccounts)),
        )
        .await;
    let token = h.token(exporter).await;
    let csv = format!("{}&format=csv", bank(run));

    let (status, _, file) = download(&app, &token, &csv).await;
    assert_eq!(status, StatusCode::OK);
    let audit = last_export(&h).await;
    let digest = audit["transfer_sha256"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(audit.get("payload_sha256").is_none(), "{audit}");
    assert_eq!(digest.len(), 64, "{audit}");
    assert_ne!(
        digest,
        console_payroll_adapter_postgres::exports::sha256_hex(&file),
        "the audit never digests the file's numbers"
    );
    question_emptied(&h, run).await;
    assert_eq!(
        download(&app, &token, &csv).await.0,
        StatusCode::OK,
        "the same file again"
    );

    re_entered(&h, employee).await;
    let (status, body) = call(&app, &token, "GET", &csv, None).await;
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("bank_transfer_file_recorded")),
        "{body}"
    );
    let replace = format!("{csv}&replace=true");
    assert_eq!(download(&app, &token, &replace).await.0, StatusCode::OK);
    assert_eq!(last_export(&h).await["replace"], true);
}

/// A marked copy is of the file that went to the bank: before any did there is none to mark, and
/// after, the copy is that file, marked in its name and batch reference, refused once the file
/// as it stands would pay differently.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_marked_copy_is_of_the_file_submitted_to_the_bank(pool: PgPool) {
    let h = Harness::new(pool, "bank-copy").await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (run, employee) = h.run_with_line("DISBURSEMENT_SCHEDULED", exporter).await;
    h.account_on_file(employee, exporter, true).await;
    calculate(&h, run, 2_000_000).await;
    let app = h
        .app_with_vault(
            &["payroll-exports"],
            Some(std::sync::Arc::new(harness::SyntheticAccounts)),
        )
        .await;
    let token = h.token(exporter).await;
    let csv = format!("{}&format=csv", bank(run));
    let copy = format!("{csv}&duplicate=true");

    let (status, body) = call(&app, &token, "GET", &copy, None).await;
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("bank_transfer_not_submitted")),
        "{body}"
    );
    assert_eq!(download(&app, &token, &csv).await.0, StatusCode::OK);
    // rls-arming: ok owner records the bank submission of the file downloaded.
    sqlx::query(
        "INSERT INTO payroll_disbursements (org_id, run_id, scheduled_at, status, attested_by, attested_at, submitted_transfer) \
         SELECT org_id, id, now(), 'SUBMITTED_TO_BANK', $2, now(), bank_transfer_file \
           FROM payroll_draft_runs WHERE id = $1",
    )
    .bind(run)
    .bind(exporter.as_uuid())
    .execute(&h.pool)
    .await
    .unwrap();
    let (status, name, file) = download(&app, &token, &copy).await;
    assert_eq!(status, StatusCode::OK);
    assert!(name.contains("-dup."), "{name}");
    assert!(String::from_utf8_lossy(&file).contains("-DUP"));

    re_entered(&h, employee).await;
    let (status, body) = call(&app, &token, "GET", &copy, None).await;
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (StatusCode::CONFLICT, Some("bank_transfer_copy_changed")),
        "{body}"
    );
}

/// A download and the bank submission take the run in turn: a download that waited for a
/// submission in progress finds the file with the bank and issues no second one.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_download_waits_for_a_bank_submission_in_progress(pool: PgPool) {
    let h = Harness::new(pool, "bank-race-submit").await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (run, employee) = h.run_with_line("DISBURSEMENT_SCHEDULED", exporter).await;
    h.account_on_file(employee, exporter, true).await;
    calculate(&h, run, 2_000_000).await;
    let app = h
        .app_with_vault(
            &["payroll-exports"],
            Some(std::sync::Arc::new(harness::SyntheticAccounts)),
        )
        .await;
    let token = h.token(exporter).await;
    // rls-arming: ok owner holds the run as a submission does, and records the submission.
    let mut submission = h.pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM payroll_draft_runs WHERE id = $1 FOR UPDATE")
        .bind(run)
        .execute(&mut *submission)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO payroll_disbursements (org_id, run_id, scheduled_at, status, attested_by, attested_at, submitted_transfer) \
         VALUES ($1, $2, now(), 'SUBMITTED_TO_BANK', $3, now(), '[]'::jsonb)",
    )
    .bind(h.org.as_uuid())
    .bind(run)
    .bind(exporter.as_uuid())
    .execute(&mut *submission)
    .await
    .unwrap();
    let uri = format!("{}&format=csv", bank(run));
    let file = tokio::spawn(async move { call(&app, &token, "GET", &uri, None).await });
    assert!(
        comes_to_wait(&h.pool).await,
        "the download waits for the submission"
    );
    submission.commit().await.unwrap();
    let (status, body) = file.await.unwrap();
    assert_eq!(
        (status, body["error"]["code"].as_str()),
        (
            StatusCode::CONFLICT,
            Some("bank_transfer_already_submitted")
        ),
        "{body}"
    );
}

/// The accounts of the file's people are held while it is read: a download that waited for an
/// account write in progress judges and opens the account as written, never an older version.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_download_waits_for_an_account_write_in_progress(pool: PgPool) {
    let h = Harness::new(pool, "bank-race-account").await;
    let exporter = h.user("exporter").await;
    pay_view::grant_pay_levels(&h.pool, h.org, exporter, &["view", "edit", "export"]).await;
    pay_view::grant_bank_levels(&h.pool, h.org, exporter, &["view", "export"]).await;
    let (run, employee) = h.run_with_line("APPROVED", exporter).await;
    h.account_on_file(employee, exporter, true).await;
    calculate(&h, run, 2_000_000).await;
    let app = h
        .app_with_vault(
            &["payroll-exports"],
            Some(std::sync::Arc::new(harness::SyntheticAccounts)),
        )
        .await;
    let token = h.token(exporter).await;
    // rls-arming: ok owner replaces the account as HR's entry does: a new version, unconfirmed.
    let mut write = h.pool.begin().await.unwrap();
    sqlx::query(
        "UPDATE employee_bank_accounts SET recorded_at = now(), confirmed_by = NULL, confirmed_at = NULL \
          WHERE employee_id = $1",
    )
    .bind(employee)
    .execute(&mut *write)
    .await
    .unwrap();
    let uri = format!("{}&format=csv", bank(run));
    let file = tokio::spawn(async move { download(&app, &token, &uri).await });
    assert!(
        comes_to_wait(&h.pool).await,
        "the download waits for the account write"
    );
    write.commit().await.unwrap();
    assert_eq!(file.await.unwrap().0, StatusCode::OK);
    assert_eq!(
        last_export(&h).await["transfer_count"],
        0,
        "the replaced account is not confirmed, so the file pays no one"
    );
}

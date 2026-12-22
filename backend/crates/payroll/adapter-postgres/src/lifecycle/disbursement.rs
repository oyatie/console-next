// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{Disbursement, LifecycleError, invalid_state, run_head};
use sqlx::{Postgres, Row, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

fn disbursement_from_row(row: &sqlx::postgres::PgRow) -> Result<Disbursement, LifecycleError> {
    Ok(Disbursement {
        id: row.try_get("id")?,
        run_id: row.try_get("run_id")?,
        scheduled_at: row.try_get("scheduled_at")?,
        status: row.try_get("status")?,
        attested_by: row.try_get("attested_by")?,
        attested_at: row.try_get("attested_at")?,
        reason: row.try_get("reason")?,
        created_at: row.try_get("created_at")?,
        updated_at: row.try_get("updated_at")?,
        outstanding_won: row.try_get("outstanding_won")?,
    })
}

pub async fn get_disbursement_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
) -> Result<Option<Disbursement>, LifecycleError> {
    let row = sqlx::query(
        "SELECT id, run_id, scheduled_at, status, attested_by, attested_at, reason, \
                created_at, updated_at, outstanding_won \
         FROM payroll_disbursements WHERE run_id = $1",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?;
    row.as_ref().map(disbursement_from_row).transpose()
}

pub async fn schedule_disbursement_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    scheduled_at: OffsetDateTime,
) -> Result<Disbursement, LifecycleError> {
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Err(LifecycleError::NotFound);
    };
    crate::pay_groups::exit_payment_receipts::validate_release(tx, run_id, Some(scheduled_at))
        .await?;
    if run.status != "APPROVED" {
        return Err(invalid_state("schedule disbursement for", &run.status));
    }
    let row = sqlx::query(
        "INSERT INTO payroll_disbursements (org_id, run_id, scheduled_at) \
         SELECT r.org_id, r.id, $2 FROM payroll_draft_runs r WHERE r.id = $1 \
         ON CONFLICT (run_id) DO NOTHING \
         RETURNING id, run_id, scheduled_at, status, attested_by, attested_at, reason, \
                   created_at, updated_at, outstanding_won",
    )
    .bind(run_id)
    .bind(scheduled_at)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some(row) = row else {
        return Err(LifecycleError::InvalidState(
            "a disbursement is already scheduled for this run".to_owned(),
        ));
    };
    sqlx::query(
        "UPDATE payroll_draft_runs SET status = 'DISBURSEMENT_SCHEDULED', updated_at = now() \
         WHERE id = $1",
    )
    .bind(run_id)
    .execute(tx.as_mut())
    .await?;
    disbursement_from_row(&row)
}

/// What a bank submission records, and the PAID check against it. The file that reaches
/// the bank is the one downloaded for it, so a submission records that file; a run whose
/// file was never downloaded records the file as it stands. PAID attests that file: each
/// line it paid must still carry that net, and the approved net it left unpaid is recorded
/// as outstanding. Who the file paid is not judged again from the accounts as they stand
/// now: the bank paid the file it was given.
async fn transfer_file_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    new_status: &str,
) -> Result<(Option<serde_json::Value>, Option<i64>), LifecycleError> {
    if !matches!(new_status, "SUBMITTED_TO_BANK" | "PAID") {
        return Ok((None, None));
    }
    let batch = crate::exports::load_bank_transfer_batch_in_tx(tx, run_id).await?;
    if new_status == "SUBMITTED_TO_BANK" {
        let record = batch.transfer_record();
        let downloaded: Option<serde_json::Value> =
            sqlx::query_scalar("SELECT bank_transfer_file FROM payroll_draft_runs WHERE id = $1")
                .bind(run_id)
                .fetch_one(tx.as_mut())
                .await?;
        return Ok((Some(downloaded.unwrap_or(record)), None));
    }
    let submitted: Option<serde_json::Value> = sqlx::query_scalar(
        "SELECT submitted_transfer FROM payroll_disbursements WHERE run_id = $1",
    )
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    // A file submitted before files were recorded is checked against the file as it stands.
    let outstanding = match &submitted {
        Some(file) => batch.outstanding_after(file).ok_or_else(|| {
            LifecycleError::Refused(
                console_kernel_core::KernelError::conflict(
                    "the bank transfer file submitted to the bank does not match this run's \
                     approved net pay; it cannot be attested paid",
                )
                .with_code("bank_transfer_file_changed"),
            )
        })?,
        None => batch.outstanding_won(),
    };
    let outstanding = i64::try_from(outstanding)
        .map_err(|_| LifecycleError::InvalidState("outstanding net pay overflow".to_owned()))?;
    Ok((None, Some(outstanding)))
}

pub async fn attest_disbursement_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    run_id: Uuid,
    actor: Uuid,
    new_status: &str,
    reason: Option<&str>,
) -> Result<Disbursement, LifecycleError> {
    let Some(run) = run_head(tx, run_id, true).await? else {
        return Err(LifecycleError::NotFound);
    };
    let row = sqlx::query(
        "SELECT id, run_id, scheduled_at, status, attested_by, attested_at, reason, \
                created_at, updated_at, outstanding_won \
         FROM payroll_disbursements WHERE run_id = $1 FOR UPDATE",
    )
    .bind(run_id)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some(row) = row else {
        return Err(LifecycleError::InvalidState(
            "no disbursement is scheduled for this run".to_owned(),
        ));
    };
    let current = disbursement_from_row(&row)?;
    if new_status == "SUBMITTED_TO_BANK" {
        crate::pay_groups::exit_payment_receipts::validate_release(
            tx,
            run_id,
            Some(current.scheduled_at),
        )
        .await?;
    }
    let allowed = matches!(
        (current.status.as_str(), new_status),
        ("SCHEDULED", "SUBMITTED_TO_BANK")
            | ("SUBMITTED_TO_BANK", "PAID")
            | ("SUBMITTED_TO_BANK", "FAILED")
            | ("FAILED", "SCHEDULED")
    );
    if !allowed {
        return Err(LifecycleError::InvalidTransition(format!(
            "cannot attest {new_status} from {}",
            current.status
        )));
    }
    if new_status == "PAID" && run.status != "DISBURSEMENT_SCHEDULED" {
        return Err(invalid_state("mark paid", &run.status));
    }
    if new_status == "FAILED" && reason.is_none_or(|r| r.trim().is_empty()) {
        return Err(LifecycleError::Validation(
            "a reason is required to attest a failed disbursement".to_owned(),
        ));
    }
    let (submitted_transfer, outstanding_won) = transfer_file_in_tx(tx, run_id, new_status).await?;
    let row = sqlx::query(
        "UPDATE payroll_disbursements \
         SET status = $2, attested_by = $3, attested_at = now(), \
             reason = CASE WHEN $2 = 'FAILED' THEN $4 ELSE NULL END, updated_at = now(), \
             submitted_transfer = COALESCE($5, submitted_transfer), \
             outstanding_won = COALESCE($6, outstanding_won) \
         WHERE run_id = $1 \
         RETURNING id, run_id, scheduled_at, status, attested_by, attested_at, reason, \
                   created_at, updated_at, outstanding_won",
    )
    .bind(run_id)
    .bind(new_status)
    .bind(actor)
    .bind(reason)
    .bind(submitted_transfer)
    .bind(outstanding_won)
    .fetch_one(tx.as_mut())
    .await?;
    if new_status == "FAILED" {
        // The bank refused that file: the rescheduled submission's download is recorded afresh.
        sqlx::query("UPDATE payroll_draft_runs SET bank_transfer_file = NULL WHERE id = $1")
            .bind(run_id)
            .execute(tx.as_mut())
            .await?;
    }
    if new_status == "PAID" {
        sqlx::query(
            "UPDATE payroll_draft_runs SET status = 'PAID', updated_at = now() WHERE id = $1",
        )
        .bind(run_id)
        .execute(tx.as_mut())
        .await?;
        crate::pay_groups::exit_payment_receipts::observe_paid(
            tx,
            run_id,
            row.try_get("id")?,
            actor,
        )
        .await?;
    }
    disbursement_from_row(&row)
}

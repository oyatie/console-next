// SPDX-License-Identifier: LicenseRef-Proprietary
use std::sync::Arc;

use console_comms_application::{
    InboundUpsert, MailAttachmentStore, MailServiceError, inbound_sync_audit_event,
};
use console_kernel_core::{OrgId, Timestamp, TraceContext};
use console_platform_db::{with_audit, with_org_conn};
use sqlx::{Postgres, Transaction};

use crate::{
    PgMailError, PgMailStore, insert_attachment_tx, insert_inbound_message_tx,
    resolve_inbound_thread_tx, update_thread_aggregate_tx,
};

impl PgMailStore {
    pub(super) async fn advance_skipped_uid_inner(
        &self,
        org: OrgId,
        folder_id: uuid::Uuid,
        uid_validity: i64,
        uid: u32,
    ) -> Result<(), MailServiceError> {
        let changed = with_org_conn::<_, u64, PgMailError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                ensure_reservations_complete(tx, folder_id, uid_validity, uid).await?;
                Ok(sqlx::query(
                    "UPDATE email_folders SET last_seen_uid = GREATEST(last_seen_uid, $3),
                     last_synced_at = now(), updated_at = now()
                     WHERE id = $1 AND uid_validity = $2 AND org_id = $4",
                )
                .bind(folder_id)
                .bind(uid_validity)
                .bind(i64::from(uid))
                .bind(*org.as_uuid())
                .execute(tx.as_mut())
                .await?
                .rows_affected())
            })
        })
        .await
        .map_err(MailServiceError::from)?;
        if changed != 1 {
            return Err(MailServiceError::Store);
        }
        Ok(())
    }

    pub(super) async fn upsert_inbound_inner(
        &self,
        org: OrgId,
        upsert: InboundUpsert,
        imap_sync: bool,
    ) -> Result<(bool, Option<uuid::Uuid>), PgMailError> {
        // Build the audit BEFORE the transaction so `with_audit` arms the org.
        let audit =
            inbound_sync_audit_event(upsert.id, TraceContext::generate(), Timestamp::now_utc())
                .map_err(PgMailError::Domain)?
                .with_org(org);

        with_audit::<_, _, PgMailError>(&self.pool, audit, move |tx| {
            Box::pin(async move {
                let (inserted, pending) = stage_receipt_tx(tx, org, &upsert, imap_sync).await?;
                if pending.is_none() {
                    // Webhooks use a synthetic UID under validity zero.
                    let validity =
                        (imap_sync || upsert.uid_validity != 0).then_some(upsert.uid_validity);
                    advance_folder_cursor_tx(
                        tx,
                        upsert.folder_id,
                        validity,
                        upsert.message.imap_uid,
                    )
                    .await?;
                }
                Ok((inserted, pending))
            })
        })
        .await
    }

    pub(super) async fn sync_inbound_inner(
        &self,
        org: OrgId,
        mut upsert: InboundUpsert,
        storage: Arc<dyn MailAttachmentStore>,
    ) -> Result<bool, PgMailError> {
        let folder_id = upsert.folder_id;
        let validity = upsert.uid_validity;
        let uid = upsert.message.imap_uid;
        let parts = std::mem::take(&mut upsert.message.attachments);
        let (inserted, pending) = self.upsert_inbound_inner(org, upsert, true).await?;
        let Some(message_id) = pending else {
            return Ok(inserted);
        };

        for (index, part) in parts.into_iter().enumerate() {
            let ordinal = i16::try_from(index + 1).map_err(|_| PgMailError::OperationConflict)?;
            let storage = storage.clone();
            with_org_conn::<_, (), PgMailError>(&self.pool, org, move |tx| {
                Box::pin(async move {
                    // The original key is already committed and visible to tenant erasure.
                    // Hold the row lock until PUT completes so retries and row deletion wait.
                    let row: Option<(String, String)> = sqlx::query_as(
                        "SELECT s3_key, content_type FROM email_attachments
                         WHERE message_id = $1 AND sort_order = $2 AND upload_state = 'PENDING' FOR UPDATE",
                    )
                    .bind(message_id)
                    .bind(ordinal)
                    .fetch_optional(tx.as_mut())
                    .await?;
                    if let Some((key, content_type)) = row {
                        storage.put(key, content_type, part.bytes)
                            .await
                            .map_err(PgMailError::AttachmentUpload)?;
                        sqlx::query("UPDATE email_attachments SET upload_state = 'CONFIRMED'
                                     WHERE message_id = $1 AND sort_order = $2")
                            .bind(message_id)
                            .bind(ordinal)
                            .execute(tx.as_mut())
                            .await?;
                    }
                    Ok(())
                })
            })
            .await?;
        }

        with_org_conn::<_, (), PgMailError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let complete: bool = sqlx::query_scalar(
                    "SELECT EXISTS (SELECT 1 FROM email_messages WHERE id = $1)
                    AND NOT EXISTS (SELECT 1 FROM email_attachments
                                    WHERE message_id = $1 AND upload_state = 'PENDING')",
                )
                .bind(message_id)
                .fetch_one(tx.as_mut())
                .await?;
                if !complete {
                    return Err(PgMailError::OperationConflict);
                }
                advance_folder_cursor_tx(tx, folder_id, Some(validity), uid).await
            })
        })
        .await?;
        Ok(inserted)
    }
}

/// True when a message with `message_id` already exists for this account (the
/// secondary dedupe — a Sent copy mirrored under another folder, etc.).
async fn message_id_seen(
    tx: &mut Transaction<'_, Postgres>,
    account_uuid: uuid::Uuid,
    message_id: &str,
) -> Result<bool, PgMailError> {
    let pending: Option<bool> = sqlx::query_scalar(
        "SELECT bool_or(EXISTS (SELECT 1 FROM email_attachments a
             WHERE a.message_id=m.id AND a.upload_state='PENDING'))
         FROM email_messages m WHERE account_id = $1 AND message_id = $2",
    )
    .bind(account_uuid)
    .bind(message_id)
    .fetch_one(tx.as_mut())
    .await?;
    // A Message-ID cannot authorize writing bytes into a different UID's reservation.
    if pending == Some(true) {
        return Err(PgMailError::OperationConflict);
    }
    Ok(pending.is_some())
}

/// Returns whether the message was inserted and which canonical message still has uploads.
async fn stage_receipt_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    upsert: &InboundUpsert,
    imap_sync: bool,
) -> Result<(bool, Option<uuid::Uuid>), PgMailError> {
    let org_uuid = *org.as_uuid();
    let account_uuid = *upsert.account_id.as_uuid();
    // Serialize webhook and IMAP receipts for the same logical mailbox.
    sqlx::query("SELECT id FROM email_accounts WHERE id = $1 FOR NO KEY UPDATE")
        .bind(account_uuid)
        .fetch_one(tx.as_mut())
        .await?;

    // 1. Idempotency gate on the IMAP identity: if a row already
    // exists for (account, folder, uid_validity, uid), this is a
    // re-sync — refresh its mutable flags and return `false` (no dup).
    let existing: Option<uuid::Uuid> = sqlx::query_scalar(
        r#"
        SELECT id FROM email_messages
        WHERE account_id = $1 AND folder_id = $2
          AND imap_uid_validity = $3 AND imap_uid = $4
        LIMIT 1
        "#,
    )
    .bind(account_uuid)
    .bind(upsert.folder_id)
    .bind(upsert.uid_validity)
    .bind(i64::from(upsert.message.imap_uid))
    .fetch_optional(tx.as_mut())
    .await?;

    if let Some(existing_id) = existing {
        sqlx::query(
            r#"
            UPDATE email_messages
            SET seen = $2, flagged = $3, answered = $4, draft = $5, updated_at = now()
            WHERE id = $1
            "#,
        )
        .bind(existing_id)
        .bind(upsert.message.seen)
        .bind(upsert.message.flagged)
        .bind(upsert.message.answered)
        .bind(upsert.message.draft)
        .execute(tx.as_mut())
        .await?;
        let pending: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM email_attachments WHERE message_id = $1 AND upload_state = 'PENDING')",
        )
        .bind(existing_id)
        .fetch_one(tx.as_mut())
        .await?;
        return Ok((false, pending.then_some(existing_id)));
    }

    // 2. Secondary dedupe on Message-ID within the account: a message
    // already mirrored under another folder (e.g. a Sent copy) is not
    // re-inserted; we still return `false`.
    if let Some(ref mid) = upsert.message.message_id
        && message_id_seen(tx, account_uuid, mid).await?
    {
        return Ok((false, None));
    }

    // 3. Resolve the thread by the References/subject grouping key.
    let thread_id = resolve_inbound_thread_tx(tx, org_uuid, account_uuid, upsert).await?;

    // 4. Insert the IN message. If a concurrent webhook redelivery won
    // the same IMAP-identity race, the insert is an idempotent no-op
    // and the handler reports `ingested=false` instead of surfacing
    // a unique-constraint service error.
    if !insert_inbound_message_tx(tx, org_uuid, account_uuid, thread_id, upsert).await? {
        return Ok((false, None));
    }

    // 5. Insert its attachment rows.
    let state = if imap_sync { "PENDING" } else { "CONFIRMED" };
    for att in &upsert.stored_attachments {
        insert_attachment_tx(tx, org_uuid, *upsert.id.as_uuid(), att, state).await?;
    }

    // 6. Maintain the thread aggregate + the folder high-water mark.
    update_thread_aggregate_tx(tx, thread_id, upsert).await?;
    if imap_sync && !upsert.stored_attachments.is_empty() {
        return Ok((true, Some(*upsert.id.as_uuid())));
    }

    Ok((true, None))
}

// A missing or oversized UID may already own a durable reservation from an
// earlier sync. Serialize with staging, then read a fresh snapshot before moving.
async fn ensure_reservations_complete(
    tx: &mut Transaction<'_, Postgres>,
    folder: uuid::Uuid,
    validity: i64,
    uid: u32,
) -> Result<(), PgMailError> {
    sqlx::query(
        "SELECT a.id FROM email_accounts a JOIN email_folders f ON f.account_id = a.id
                 WHERE f.id = $1 FOR NO KEY UPDATE OF a",
    )
    .bind(folder)
    .fetch_one(tx.as_mut())
    .await?;
    let pending: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM email_messages m JOIN email_attachments a
         ON a.org_id = m.org_id AND a.message_id = m.id
         WHERE m.folder_id = $1 AND m.imap_uid_validity = $2 AND m.imap_uid <= $3
           AND a.upload_state = 'PENDING')",
    )
    .bind(folder)
    .bind(validity)
    .bind(i64::from(uid))
    .fetch_one(tx.as_mut())
    .await?;
    if pending {
        return Err(PgMailError::OperationConflict);
    }
    Ok(())
}

async fn advance_folder_cursor_tx(
    tx: &mut Transaction<'_, Postgres>,
    folder_id: uuid::Uuid,
    uid_validity: Option<i64>,
    imap_uid: u32,
) -> Result<(), PgMailError> {
    if let Some(validity) = uid_validity {
        ensure_reservations_complete(tx, folder_id, validity, imap_uid).await?;
    }
    sqlx::query(
        r#"
        UPDATE email_folders
        SET uid_validity = COALESCE(uid_validity, $2),
            last_seen_uid = CASE WHEN $2 IS NOT NULL AND (uid_validity IS NULL OR uid_validity = $2)
                THEN GREATEST(last_seen_uid, $3) ELSE last_seen_uid END,
            unread_count = (
                SELECT COUNT(*) FROM email_messages
                WHERE folder_id = $1 AND seen = FALSE
            ),
            total_count = (
                SELECT COUNT(*) FROM email_messages WHERE folder_id = $1
            ),
            last_synced_at = now(),
            updated_at = now()
        WHERE id = $1
        "#,
    )
    .bind(folder_id)
    .bind(uid_validity)
    .bind(i64::from(imap_uid))
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::{
    CredentialCipher, FetchedMessage, FolderCursor, ImapClient, MAX_PREPARED_MAIL_BYTES,
    MailAttachmentStore, MailReadStore, MailServiceError, StoredAccount, SyncOutcome, SyncService,
};

/// Result of fetching one inbound message by IMAP UID.
#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub enum FetchMessageOutcome {
    /// Raw RFC822 payload was within size limits and parsed into a message.
    Message(FetchedMessage),
    /// Raw RFC822 payload exceeded the size ceiling and was skipped without parsing.
    SkippedOversized { uid: u32, size_bytes: u32 },
    /// UID disappeared or returned no body on the server.
    Missing,
}

impl<R, I, A, C> SyncService<R, I, A, C>
where
    R: MailReadStore,
    I: ImapClient,
    A: MailAttachmentStore + 'static,
    C: CredentialCipher,
{
    pub(crate) async fn apply_fetch(
        &self,
        account: &StoredAccount,
        cursor: &FolderCursor,
        validity: i64,
        fetched: FetchMessageOutcome,
        outcome: &mut SyncOutcome,
    ) -> Result<(), MailServiceError> {
        let folder_id = cursor.folder_id;
        match fetched {
            FetchMessageOutcome::Message(message) => {
                let inserted = self
                    .persist_message(account, folder_id, validity, message)
                    .await?;
                if inserted {
                    outcome.messages_upserted += 1;
                } else {
                    outcome.messages_skipped_duplicate += 1;
                }
            }
            FetchMessageOutcome::SkippedOversized { uid, size_bytes } => {
                tracing::warn!(
                    folder_id = %folder_id,
                    uid,
                    size_bytes,
                    limit = MAX_PREPARED_MAIL_BYTES,
                    "skipping oversized inbound IMAP message"
                );
                self.store
                    .advance_folder_cursor(account.org_id, folder_id, validity, i64::from(uid))
                    .await?;
                outcome.messages_skipped_oversized += 1;
            }
            FetchMessageOutcome::Missing => {}
        }
        Ok(())
    }
}

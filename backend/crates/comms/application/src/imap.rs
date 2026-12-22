// SPDX-License-Identifier: LicenseRef-Proprietary
//! IMAP transport limits, message types and client ports.
use console_comms_domain::{MailSecurity, MessageAddress};
use console_kernel_core::Timestamp;
use secrecy::SecretString;

use crate::{EmailAccountId, MailFuture, MailServiceError, TestConnectionResult};

/// The maximum number of NEW messages a single sync pass will fetch per folder.
/// Bounds the work (and memory) of any one pass — including the initial backfill
/// — so a huge mailbox is drained over several passes rather than in one burst.
pub const SYNC_BATCH_LIMIT: u32 = 200;

/// Allow a base64-encoded 25 MiB attachment plus envelope and MIME headers.
/// Request one sentinel octet beyond the limit, without setting the seen flag.
pub const MAX_INBOUND_MESSAGE_BYTES: usize = 40 * 1024 * 1024;
pub const SYNC_FETCH_ITEMS: &str = "(UID FLAGS INTERNALDATE BODY.PEEK[]<0.41943041>)";

/// Terminal per-UID outcomes. A transport error remains retryable.
pub enum ImapFetch {
    Message(Box<FetchedMessage>),
    Oversized,
    /// The server knows the message but sent no body for it.
    NoBody,
    Malformed,
    Vanished,
}

/// A message the pass moved past without storing it. It carries ids only, so an
/// observer can log it without an address, subject or content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkippedMessage {
    pub reason: &'static str,
    pub account_id: EmailAccountId,
    pub folder_id: uuid::Uuid,
    pub uid: u32,
}

/// The outcome of one account sync pass — a small, non-secret summary for logs
/// and the worker's cadence accounting.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SyncOutcome {
    pub folders_synced: u32,
    pub messages_upserted: u32,
    pub messages_skipped_duplicate: u32,
    pub messages_oversized: u32,
    pub messages_no_body: u32,
    pub messages_malformed: u32,
    pub messages_vanished: u32,
}

/// One folder to mirror, as the IMAP client reports it on a `LIST` + `SELECT`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImapFolder {
    /// The server-side mailbox path (e.g. `INBOX`, `[Gmail]/Sent Mail`).
    pub imap_path: String,
    /// The classified role (Inbox/Sent/…); `Custom` for anything unrecognized.
    pub role: console_comms_domain::FolderRole,
    /// A human display name (the last path segment, server-decoded).
    pub name: String,
}

/// The folder's IMAP selection state — the cursor inputs the sync engine needs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ImapSelect {
    /// The mailbox `UIDVALIDITY`. If it differs from the persisted value the
    /// stored UIDs are stale and the folder cursor must reset (RFC 3501).
    pub uid_validity: u32,
    /// The mailbox `UIDNEXT` (the UID the next arriving message will get), used
    /// to bound a `UID FETCH` range. `None` if the server omits it.
    pub uid_next: Option<u32>,
    /// Total message count reported by `SELECT` (`EXISTS`).
    pub exists: u32,
}

/// A single fetched message, already MIME-parsed by the adapter (`mail-parser`)
/// into the fields the store persists. The body is split into text/html; the
/// attachments carry their bytes for upload.
#[derive(Clone)]
pub struct FetchedMessage {
    /// The server UID within the selected folder (unique per UIDVALIDITY).
    pub imap_uid: u32,
    /// The RFC 5322 `Message-ID` (already trimmed of `<>`-less garbage); `None`
    /// for the rare message that omits one (deduped on UID alone then).
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub from: Option<MessageAddress>,
    pub to: Vec<MessageAddress>,
    pub cc: Vec<MessageAddress>,
    pub subject: String,
    pub body_text: Option<String>,
    pub body_html: Option<String>,
    pub seen: bool,
    pub flagged: bool,
    pub answered: bool,
    pub draft: bool,
    /// The server `INTERNALDATE` (or the `Date:` header) as a unix timestamp.
    pub received_at: Timestamp,
    pub attachments: Vec<FetchedAttachment>,
}

impl std::fmt::Debug for FetchedMessage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Never print body or recipient detail at Debug (it can carry PII); show
        // only the non-secret identity + shape.
        f.debug_struct("FetchedMessage")
            .field("imap_uid", &self.imap_uid)
            .field("message_id", &self.message_id)
            .field("subject_len", &self.subject.len())
            .field("to_count", &self.to.len())
            .field("attachments", &self.attachments.len())
            .field("seen", &self.seen)
            .finish()
    }
}

/// A parsed attachment part, with its decoded bytes ready to upload to storage.
#[derive(Clone)]
pub struct FetchedAttachment {
    pub filename: String,
    pub content_type: String,
    pub bytes: Vec<u8>,
    pub content_id: Option<String>,
    pub is_inline: bool,
}

impl std::fmt::Debug for FetchedAttachment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FetchedAttachment")
            .field("filename", &self.filename)
            .field("content_type", &self.content_type)
            .field("bytes", &format_args!("<{} bytes>", self.bytes.len()))
            .field("is_inline", &self.is_inline)
            .finish()
    }
}

/// Maximum bytes of a single inbound attachment to mirror into storage. Larger
/// parts are skipped during sync.
pub const MAX_INBOUND_ATTACHMENT_BYTES: usize = 25 * 1024 * 1024;

/// The decrypted IMAP transport config for one sync pass. The password lives in
/// a [`SecretString`] and is redacted in `Debug`; it is dropped (zeroized by
/// `SecretString`) when the pass ends.
#[derive(Clone)]
pub struct ImapTransportConfig {
    pub host: String,
    pub port: u16,
    pub security: MailSecurity,
    pub username: String,
    pub password: SecretString,
}

impl std::fmt::Debug for ImapTransportConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ImapTransportConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("security", &self.security)
            .field("username", &self.username)
            .field("password", &"[REDACTED]")
            .finish()
    }
}

/// An authenticated IMAP session for one account. Folder-scoped operations run
/// against the currently selected folder. The session owns the connection and
/// closes it on drop / `logout`.
pub trait ImapSession: Send {
    /// List the mailboxes to mirror (already role-classified).
    fn list_folders(&mut self) -> MailFuture<'_, Result<Vec<ImapFolder>, MailServiceError>>;

    /// SELECT a folder and return its UIDVALIDITY/UIDNEXT/EXISTS cursor inputs.
    fn select<'a>(
        &'a mut self,
        imap_path: &'a str,
    ) -> MailFuture<'a, Result<ImapSelect, MailServiceError>>;

    /// Return the lowest UIDs above the cursor in ascending order, without bodies.
    fn uids_since(
        &mut self,
        since_uid: u32,
        limit: u32,
    ) -> MailFuture<'_, Result<Vec<u32>, MailServiceError>>;

    /// Fetch one body without changing its seen flag. A vanished UID has no body.
    fn fetch_message(&mut self, uid: u32) -> MailFuture<'_, Result<ImapFetch, MailServiceError>>;

    /// Best-effort logout. Errors here are ignored by the engine.
    fn logout(&mut self) -> MailFuture<'_, ()>;
}

/// The IMAP client port: connect + authenticate to an account's mailbox over a
/// TLS-pinned, SSRF-guarded transport, returning an [`ImapSession`]. The single
/// implementation (`AsyncImapClient`, in `console-comms-adapter-imap`) performs the
/// resolve-once/pin-IP/denylist guard and the rustls handshake; the engine
/// speaks only to this trait so it is testable against a fake client.
pub trait ImapClient: Send + Sync {
    /// Open + authenticate a session. The boxed session is the per-account
    /// connection the engine drives.
    fn connect<'a>(
        &'a self,
        config: &'a ImapTransportConfig,
    ) -> MailFuture<'a, Result<Box<dyn ImapSession>, MailServiceError>>;

    /// Connect + authenticate WITHOUT selecting any folder, then disconnect — the
    /// IMAP half of `/mail/account/test-connection`. Returns a structured result
    /// (never a raw transport string).
    fn test_connection<'a>(
        &'a self,
        config: &'a ImapTransportConfig,
    ) -> MailFuture<'a, Result<TestConnectionResult, MailServiceError>>;
}

impl MailServiceError {
    /// The stable, non-secret transport code for a sync error (for the lifecycle
    /// stamp + logs). Non-transport errors collapse to a coarse token.
    #[must_use]
    pub fn transport_code(&self) -> &'static str {
        match self {
            Self::Transport { code } => code,
            Self::NotConfigured => "not_configured",
            Self::Cipher => "cipher_error",
            Self::Store => "store_error",
            Self::RateLimited { .. } => "rate_limited",
            Self::Domain(_) => "validation_error",
            Self::OperationConflict => "operation_conflict",
            Self::AdmissionUnknown { .. } => "admission_unknown",
        }
    }
}

/// Map a sync error to the `email_accounts.sync_status` enum token.
#[must_use]
pub(super) fn sync_status_for(err: &MailServiceError) -> &'static str {
    match err {
        MailServiceError::Transport { code } if *code == "auth_failed" => "AUTH_FAILED",
        MailServiceError::Transport { .. } => "UNREACHABLE",
        // A store/cipher/validation fault is an internal problem, not an account
        // reachability problem — surface it as UNREACHABLE so the operator
        // re-checks, but it is distinct in the logged transport_code.
        _ => "UNREACHABLE",
    }
}

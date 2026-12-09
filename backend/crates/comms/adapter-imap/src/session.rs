// SPDX-License-Identifier: LicenseRef-Proprietary
use async_imap::Session;
use async_imap::types::{Fetch, Flag, Name};
use console_comms_application::{
    FetchMessageOutcome, FetchedMessage, ImapFolder, ImapSelect, ImapSession, MailFuture,
    MailServiceError,
};
use console_comms_domain::FolderRole;
use futures::StreamExt;
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::bounded_stream::{BoundedImapStream, ReadBudget};
use crate::parse::{self, MessageFlags};

const COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);
const MAX_RAW_MESSAGE_BYTES: u32 = console_comms_application::MAX_PREPARED_MAIL_BYTES as u32;
const FETCH_RESPONSE_HEADROOM_BYTES: u64 = 256 * 1024;

fn bounded_body_fetch_items(max_bytes: u32) -> String {
    let probe_bytes = u64::from(max_bytes) + 1;
    format!("(UID FLAGS INTERNALDATE BODY.PEEK[]<0.{probe_bytes}>)")
}

const fn fetch_response_budget(max_bytes: u32) -> u64 {
    max_bytes as u64 + FETCH_RESPONSE_HEADROOM_BYTES
}

async fn with_timeout<R, F>(code: &'static str, fut: F) -> Result<R, MailServiceError>
where
    F: std::future::Future<Output = Result<R, MailServiceError>>,
{
    tokio::time::timeout(COMMAND_TIMEOUT, fut)
        .await
        .map_err(|_| MailServiceError::Transport { code })?
}

/// An authenticated IMAP session driving one account's mailbox.
pub(super) struct AsyncImapSession<T: AsyncRead + AsyncWrite + Unpin + std::fmt::Debug> {
    // `Option` so `logout` or a hard-cap abort can drop and close the session.
    pub(super) session: Option<Session<BoundedImapStream<T>>>,
    pub(super) read_budget: ReadBudget,
}

impl<T: AsyncRead + AsyncWrite + Unpin + std::fmt::Debug> AsyncImapSession<T> {
    pub(super) fn new(session: Session<BoundedImapStream<T>>, read_budget: ReadBudget) -> Self {
        Self {
            session: Some(session),
            read_budget,
        }
    }

    fn session_mut(&mut self) -> Result<&mut Session<BoundedImapStream<T>>, MailServiceError> {
        self.session.as_mut().ok_or(MailServiceError::Transport {
            code: "session_closed",
        })
    }

    fn fetch_error(&mut self) -> MailServiceError {
        if self.read_budget.was_exceeded() {
            // Drop the desynced socket so no subsequent command reuses it.
            self.session = None;
            MailServiceError::Transport {
                code: "fetch_response_too_large",
            }
        } else {
            MailServiceError::Transport {
                code: "fetch_failed",
            }
        }
    }
}

impl<T: AsyncRead + AsyncWrite + Unpin + std::fmt::Debug + Send> ImapSession
    for AsyncImapSession<T>
{
    fn list_folders(&mut self) -> MailFuture<'_, Result<Vec<ImapFolder>, MailServiceError>> {
        Box::pin(with_timeout("list_timeout", async move {
            let session = self.session_mut()?;
            let mut stream = session.list(Some(""), Some("*")).await.map_err(|_| {
                MailServiceError::Transport {
                    code: "list_failed",
                }
            })?;
            let mut folders = Vec::new();
            while let Some(item) = stream.next().await {
                let name = item.map_err(|_| MailServiceError::Transport {
                    code: "list_failed",
                })?;
                if let Some(folder) = folder_from_name(&name) {
                    folders.push(folder);
                }
            }
            Ok(folders)
        }))
    }

    fn select<'a>(
        &'a mut self,
        imap_path: &'a str,
    ) -> MailFuture<'a, Result<ImapSelect, MailServiceError>> {
        Box::pin(with_timeout("select_timeout", async move {
            let session = self.session_mut()?;
            let mailbox =
                session
                    .select(imap_path)
                    .await
                    .map_err(|_| MailServiceError::Transport {
                        code: "select_failed",
                    })?;
            Ok(ImapSelect {
                // A mailbox with no UIDVALIDITY is non-conformant; treat it as 0 so
                // the engine resets the cursor (refetch from the floor).
                uid_validity: mailbox.uid_validity.unwrap_or(0),
                uid_next: mailbox.uid_next,
                exists: mailbox.exists,
            })
        }))
    }

    fn uids_since(
        &mut self,
        since_uid: u32,
        limit: u32,
    ) -> MailFuture<'_, Result<Vec<u32>, MailServiceError>> {
        Box::pin(with_timeout("fetch_timeout", async move {
            if limit == 0 || since_uid == u32::MAX {
                return Ok(Vec::new());
            }
            let range = format!("{}:*", since_uid + 1);
            let mut stream = self
                .session_mut()?
                .uid_fetch(range, "(UID)")
                .await
                .map_err(|_| MailServiceError::Transport {
                    code: "fetch_failed",
                })?;
            // A server may return unordered results, or the highest existing UID
            // when the requested range starts beyond it.
            let mut uids = std::collections::BTreeSet::new();
            while let Some(item) = stream.next().await {
                let fetch = item.map_err(|_| MailServiceError::Transport {
                    code: "fetch_failed",
                })?;
                if let Some(uid) = fetch.uid.filter(|uid| *uid > since_uid) {
                    uids.insert(uid);
                    if uids.len() > limit as usize {
                        uids.pop_last();
                    }
                }
            }
            Ok(uids.into_iter().collect())
        }))
    }

    fn fetch_message(
        &mut self,
        uid: u32,
    ) -> MailFuture<'_, Result<FetchMessageOutcome, MailServiceError>> {
        Box::pin(with_timeout("fetch_timeout", async move {
            let _budget_guard = self
                .read_budget
                .arm(fetch_response_budget(MAX_RAW_MESSAGE_BYTES));

            let mut declared_size = None;
            let preflight_res = async {
                let mut size_stream = self
                    .session_mut()
                    .map_err(Some)?
                    .uid_fetch(uid.to_string(), "(UID RFC822.SIZE)")
                    .await
                    .map_err(|_| None)?;
                while let Some(item) = size_stream.next().await {
                    let fetch = item.map_err(|_| None)?;
                    if fetch.uid == Some(uid) && fetch.size.is_some() {
                        declared_size = fetch.size;
                    }
                }
                Ok::<(), Option<MailServiceError>>(())
            }
            .await;
            if let Err(err) = preflight_res {
                return Err(err.unwrap_or_else(|| self.fetch_error()));
            }
            if let Some(bytes) = declared_size
                && bytes > MAX_RAW_MESSAGE_BYTES
            {
                return Ok(FetchMessageOutcome::SkippedOversized {
                    uid,
                    size_bytes: bytes,
                });
            }

            let fetch_items = bounded_body_fetch_items(MAX_RAW_MESSAGE_BYTES);
            let mut outcome = FetchMessageOutcome::Missing;
            let body_res = async {
                let mut stream = self
                    .session_mut()
                    .map_err(Some)?
                    .uid_fetch(uid.to_string(), &fetch_items)
                    .await
                    .map_err(|_| None)?;
                while let Some(item) = stream.next().await {
                    let fetch = item.map_err(|_| None)?;
                    if fetch.uid == Some(uid)
                        && let Some(body) = fetch.body()
                    {
                        if body.len() > MAX_RAW_MESSAGE_BYTES as usize {
                            outcome = FetchMessageOutcome::SkippedOversized {
                                uid,
                                size_bytes: u32::try_from(body.len()).unwrap_or(u32::MAX),
                            };
                        } else if let Some(msg) = fetched_to_message(uid, &fetch) {
                            outcome = FetchMessageOutcome::Message(msg);
                        }
                    }
                }
                Ok::<(), Option<MailServiceError>>(())
            }
            .await;
            if let Err(err) = body_res {
                return Err(err.unwrap_or_else(|| self.fetch_error()));
            }
            Ok(outcome)
        }))
    }

    fn logout(&mut self) -> MailFuture<'_, ()> {
        Box::pin(async move {
            if let Some(mut session) = self.session.take() {
                let _ = tokio::time::timeout(COMMAND_TIMEOUT, session.logout()).await;
            }
        })
    }
}

/// Classify a `LIST` entry into a [`ImapFolder`], or `None` for a `\Noselect`
/// container that holds no messages.
fn folder_from_name(name: &Name) -> Option<ImapFolder> {
    use async_imap::types::NameAttribute;
    if name
        .attributes()
        .iter()
        .any(|a| matches!(a, NameAttribute::NoSelect))
    {
        return None;
    }
    let path = name.name().to_owned();
    let role = classify_role(&path, name.delimiter());
    let display = display_name(&path, name.delimiter());
    Some(ImapFolder {
        imap_path: path,
        role,
        name: display,
    })
}

/// Map a mailbox path to a [`FolderRole`] by its (case-insensitive) leaf name.
fn classify_role(path: &str, delimiter: Option<&str>) -> FolderRole {
    let leaf = leaf_segment(path, delimiter).to_ascii_uppercase();
    match leaf.as_str() {
        "INBOX" => FolderRole::Inbox,
        "SENT" | "SENT ITEMS" | "SENT MAIL" | "SENT MESSAGES" => FolderRole::Sent,
        "DRAFTS" | "DRAFT" => FolderRole::Drafts,
        "ARCHIVE" | "ALL MAIL" => FolderRole::Archive,
        "TRASH" | "DELETED" | "DELETED ITEMS" | "BIN" => FolderRole::Trash,
        "JUNK" | "SPAM" | "JUNK E-MAIL" => FolderRole::Junk,
        _ => FolderRole::Custom,
    }
}

/// The human display name is the last path segment.
fn display_name(path: &str, delimiter: Option<&str>) -> String {
    let leaf = leaf_segment(path, delimiter);
    if leaf.trim().is_empty() {
        path.to_owned()
    } else {
        leaf.to_owned()
    }
}

/// The final hierarchy segment of a mailbox path (`[Gmail]/Sent Mail` → `Sent
/// Mail`), split on the server's hierarchy delimiter (default `/`).
fn leaf_segment<'a>(path: &'a str, delimiter: Option<&str>) -> &'a str {
    let delim = delimiter.filter(|d| !d.is_empty()).unwrap_or("/");
    path.rsplit(delim).next().unwrap_or(path)
}

/// Convert one `Fetch` (UID + FLAGS + INTERNALDATE + BODY.PEEK[]) into the
/// application's parsed message.
fn fetched_to_message(uid: u32, fetch: &Fetch) -> Option<FetchedMessage> {
    let body = fetch.body()?;
    let flags = flags_of(fetch);
    // async-imap's INTERNALDATE is a `chrono::DateTime<FixedOffset>`; convert via
    // its unix-second timestamp so this crate never names `chrono` directly.
    let internal = fetch
        .internal_date()
        .and_then(|dt| OffsetDateTime::from_unix_timestamp(dt.timestamp()).ok());
    parse::parse_message(uid, flags, internal, body)
}

/// Map the IMAP `FLAGS` set to the boolean flags the engine persists.
fn flags_of(fetch: &Fetch) -> MessageFlags {
    let mut flags = MessageFlags::default();
    for flag in fetch.flags() {
        match flag {
            Flag::Seen => flags.seen = true,
            Flag::Flagged => flags.flagged = true,
            Flag::Answered => flags.answered = true,
            Flag::Draft => flags.draft = true,
            _ => {}
        }
    }
    flags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_role_maps_well_known_folders() {
        assert_eq!(classify_role("INBOX", None), FolderRole::Inbox);
        assert_eq!(
            classify_role("[Gmail]/Sent Mail", Some("/")),
            FolderRole::Sent
        );
        assert_eq!(classify_role("Drafts", None), FolderRole::Drafts);
        assert_eq!(classify_role("Junk", None), FolderRole::Junk);
        assert_eq!(classify_role("Trash", None), FolderRole::Trash);
        assert_eq!(
            classify_role("Projects/2026", Some("/")),
            FolderRole::Custom
        );
    }

    #[test]
    fn leaf_segment_handles_nested_paths() {
        assert_eq!(leaf_segment("[Gmail]/Sent Mail", Some("/")), "Sent Mail");
        assert_eq!(leaf_segment("INBOX", Some("/")), "INBOX");
        assert_eq!(leaf_segment("a.b.c", Some(".")), "c");
    }

    #[tokio::test]
    async fn attachment_folder_fetches_ordered_individual_bodies() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        // 22 individually valid 24 MiB parts exceed a 512 MiB worker in aggregate.
        // Stream the fixture so the mock mailbox does not hold the batch either.
        const MESSAGES: u32 = 22;
        const PART_BYTES: usize = 24 * 1024 * 1024;
        let (client, server) = tokio::io::duplex(64 * 1024);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut commands = BufReader::new(read).lines();
            let login = commands.next_line().await.unwrap().unwrap();
            let tag = login.split_whitespace().next().unwrap();
            write
                .write_all(format!("{tag} OK logged in\r\n").as_bytes())
                .await
                .unwrap();
            let lookup = commands.next_line().await.unwrap().unwrap();
            assert!(lookup.ends_with("UID FETCH 1:* (UID)"));
            for uid in (1..=MESSAGES + 1).rev() {
                write
                    .write_all(format!("* {uid} FETCH (UID {uid})\r\n").as_bytes())
                    .await
                    .unwrap();
            }
            let tag = lookup.split_whitespace().next().unwrap();
            write
                .write_all(format!("{tag} OK UIDs\r\n").as_bytes())
                .await
                .unwrap();

            let head = b"From: a@example.org\r\nSubject: Photo\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=parts\r\n\r\n--parts\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=photo.bin\r\n\r\n";
            let tail = b"\r\n--parts--\r\n";
            let chunk = [b'x'; 16 * 1024];
            let expected_items = bounded_body_fetch_items(MAX_RAW_MESSAGE_BYTES);
            for uid in 1..=MESSAGES {
                let size = head.len() + PART_BYTES + tail.len();
                let preflight = commands.next_line().await.unwrap().unwrap();
                assert!(preflight.ends_with(&format!("UID FETCH {uid} (UID RFC822.SIZE)")));
                let preflight_tag = preflight.split_whitespace().next().unwrap();
                write
                    .write_all(
                        format!(
                            "* {uid} FETCH (UID {uid} RFC822.SIZE {size})\r\n{preflight_tag} OK size\r\n"
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();

                let fetch = commands.next_line().await.unwrap().unwrap();
                assert!(fetch.ends_with(&format!("UID FETCH {uid} {expected_items}")));
                let tag = fetch.split_whitespace().next().unwrap();
                write
                    .write_all(
                        format!("* {uid} FETCH (UID {uid} FLAGS () BODY[]<0> {{{size}}}\r\n")
                            .as_bytes(),
                    )
                    .await
                    .unwrap();
                write.write_all(head).await.unwrap();
                for _ in 0..(PART_BYTES / chunk.len()) {
                    write.write_all(&chunk).await.unwrap();
                }
                write.write_all(tail).await.unwrap();
                write
                    .write_all(format!(")\r\n{tag} OK body\r\n").as_bytes())
                    .await
                    .unwrap();
            }
        });

        let (stream, read_budget) = BoundedImapStream::new(client);
        let session = async_imap::Client::new(stream)
            .login("tester", "fixture")
            .await
            .unwrap();
        let mut imap = AsyncImapSession::new(session, read_budget);
        let uids = imap.uids_since(0, MESSAGES).await.unwrap();
        assert_eq!(uids, (1..=MESSAGES).collect::<Vec<_>>());
        for uid in uids {
            let FetchMessageOutcome::Message(message) = imap.fetch_message(uid).await.unwrap()
            else {
                panic!("expected parsed message for uid {uid}");
            };
            assert_eq!(message.imap_uid, uid);
            assert_eq!(message.attachments.len(), 1);
            assert_eq!(message.attachments[0].bytes.len(), PART_BYTES);
        }
        server.await.unwrap();
    }

    #[tokio::test]
    async fn oversized_rfc822_message_is_skipped_before_fetching_body() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let huge = MAX_RAW_MESSAGE_BYTES + 1;
        let (client, server) = tokio::io::duplex(8 * 1024);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut commands = BufReader::new(read).lines();
            let login = commands.next_line().await.unwrap().unwrap();
            let tag = login.split_whitespace().next().unwrap();
            write
                .write_all(format!("{tag} OK logged in\r\n").as_bytes())
                .await
                .unwrap();

            let preflight = commands.next_line().await.unwrap().unwrap();
            assert!(preflight.ends_with("UID FETCH 7 (UID RFC822.SIZE)"));
            let preflight_tag = preflight.split_whitespace().next().unwrap();
            write
                .write_all(
                    format!("* 7 FETCH (UID 7 RFC822.SIZE {huge})\r\n{preflight_tag} OK size\r\n")
                        .as_bytes(),
                )
                .await
                .unwrap();
            assert!(
                commands.next_line().await.unwrap().is_none(),
                "oversized message must not issue BODY.PEEK[]"
            );
        });

        let (stream, read_budget) = BoundedImapStream::new(client);
        let session = async_imap::Client::new(stream)
            .login("tester", "fixture")
            .await
            .unwrap();
        let mut imap = AsyncImapSession::new(session, read_budget);
        assert!(matches!(
            imap.fetch_message(7).await.unwrap(),
            FetchMessageOutcome::SkippedOversized {
                uid: 7,
                size_bytes,
            } if size_bytes == huge
        ));
        drop(imap);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn missing_uid_returns_missing_outcome() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let expected_items = bounded_body_fetch_items(MAX_RAW_MESSAGE_BYTES);
        let (client, server) = tokio::io::duplex(8 * 1024);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut commands = BufReader::new(read).lines();
            let login = commands.next_line().await.unwrap().unwrap();
            let tag = login.split_whitespace().next().unwrap();
            write
                .write_all(format!("{tag} OK logged in\r\n").as_bytes())
                .await
                .unwrap();

            let preflight = commands.next_line().await.unwrap().unwrap();
            assert!(preflight.ends_with("UID FETCH 9 (UID RFC822.SIZE)"));
            let preflight_tag = preflight.split_whitespace().next().unwrap();
            write
                .write_all(format!("{preflight_tag} OK empty\r\n").as_bytes())
                .await
                .unwrap();

            let fetch = commands.next_line().await.unwrap().unwrap();
            assert!(fetch.ends_with(&format!("UID FETCH 9 {expected_items}")));
            let fetch_tag = fetch.split_whitespace().next().unwrap();
            write
                .write_all(format!("{fetch_tag} OK empty\r\n").as_bytes())
                .await
                .unwrap();
        });

        let (stream, read_budget) = BoundedImapStream::new(client);
        let session = async_imap::Client::new(stream)
            .login("tester", "fixture")
            .await
            .unwrap();
        let mut imap = AsyncImapSession::new(session, read_budget);
        assert!(matches!(
            imap.fetch_message(9).await.unwrap(),
            FetchMessageOutcome::Missing
        ));
        drop(imap);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn normal_message_with_omitted_size_parses_partial_body() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let expected_items = bounded_body_fetch_items(MAX_RAW_MESSAGE_BYTES);
        let raw = b"From: sender@example.org\r\nTo: rcpt@example.org\r\nSubject: Hello\r\n\r\nBody text\r\n";
        let (client, server) = tokio::io::duplex(8 * 1024);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut commands = BufReader::new(read).lines();
            let login = commands.next_line().await.unwrap().unwrap();
            let tag = login.split_whitespace().next().unwrap();
            write
                .write_all(format!("{tag} OK logged in\r\n").as_bytes())
                .await
                .unwrap();

            let preflight = commands.next_line().await.unwrap().unwrap();
            assert!(preflight.ends_with("UID FETCH 10 (UID RFC822.SIZE)"));
            let preflight_tag = preflight.split_whitespace().next().unwrap();
            write
                .write_all(
                    format!("* 10 FETCH (UID 10)\r\n{preflight_tag} OK no size\r\n").as_bytes(),
                )
                .await
                .unwrap();

            let fetch = commands.next_line().await.unwrap().unwrap();
            assert!(fetch.ends_with(&format!("UID FETCH 10 {expected_items}")));
            let fetch_tag = fetch.split_whitespace().next().unwrap();
            write
                .write_all(
                    format!(
                        "* 10 FETCH (UID 10 FLAGS (\\Seen) BODY[]<0> {{{}}}\r\n",
                        raw.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
            write.write_all(raw).await.unwrap();
            write
                .write_all(format!(")\r\n{fetch_tag} OK body\r\n").as_bytes())
                .await
                .unwrap();
        });

        let (stream, read_budget) = BoundedImapStream::new(client);
        let session = async_imap::Client::new(stream)
            .login("tester", "fixture")
            .await
            .unwrap();
        let mut imap = AsyncImapSession::new(session, read_budget);
        let FetchMessageOutcome::Message(msg) = imap.fetch_message(10).await.unwrap() else {
            panic!("expected parsed message");
        };
        assert_eq!(msg.imap_uid, 10);
        assert_eq!(msg.subject, "Hello");
        assert!(msg.seen);
        drop(imap);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn understated_size_is_skipped_via_bounded_partial_fetch() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let expected_items = bounded_body_fetch_items(MAX_RAW_MESSAGE_BYTES);
        let actual_len = MAX_RAW_MESSAGE_BYTES as usize + 1;
        let (client, server) = tokio::io::duplex(64 * 1024);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut commands = BufReader::new(read).lines();
            let login = commands.next_line().await.unwrap().unwrap();
            let tag = login.split_whitespace().next().unwrap();
            write
                .write_all(format!("{tag} OK logged in\r\n").as_bytes())
                .await
                .unwrap();

            let preflight = commands.next_line().await.unwrap().unwrap();
            assert!(preflight.ends_with("UID FETCH 11 (UID RFC822.SIZE)"));
            let preflight_tag = preflight.split_whitespace().next().unwrap();
            write
                .write_all(
                    format!("* 11 FETCH (UID 11 RFC822.SIZE 100)\r\n{preflight_tag} OK lied\r\n")
                        .as_bytes(),
                )
                .await
                .unwrap();

            let fetch = commands.next_line().await.unwrap().unwrap();
            assert!(fetch.ends_with(&format!("UID FETCH 11 {expected_items}")));
            let fetch_tag = fetch.split_whitespace().next().unwrap();
            write
                .write_all(
                    format!("* 11 FETCH (UID 11 FLAGS () BODY[]<0> {{{actual_len}}}\r\n")
                        .as_bytes(),
                )
                .await
                .unwrap();
            let chunk = [b'a'; 16 * 1024];
            let mut remaining = actual_len;
            while remaining >= chunk.len() {
                write.write_all(&chunk).await.unwrap();
                remaining -= chunk.len();
            }
            if remaining > 0 {
                write.write_all(&chunk[..remaining]).await.unwrap();
            }
            write
                .write_all(format!(")\r\n{fetch_tag} OK body\r\n").as_bytes())
                .await
                .unwrap();
        });

        let (stream, read_budget) = BoundedImapStream::new(client);
        let session = async_imap::Client::new(stream)
            .login("tester", "fixture")
            .await
            .unwrap();
        let mut imap = AsyncImapSession::new(session, read_budget);
        assert!(matches!(
            imap.fetch_message(11).await.unwrap(),
            FetchMessageOutcome::SkippedOversized {
                uid: 11,
                size_bytes,
            } if size_bytes as usize == actual_len
        ));
        drop(imap);
        server.await.unwrap();
    }

    #[tokio::test]
    async fn rogue_server_ignoring_partial_bound_is_aborted_at_transport_cap() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU64, Ordering};
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let expected_items = bounded_body_fetch_items(MAX_RAW_MESSAGE_BYTES);
        let cap = fetch_response_budget(MAX_RAW_MESSAGE_BYTES);
        let rogue_len = cap + 8 * 1024 * 1024;
        let bytes_written = Arc::new(AtomicU64::new(0));
        let bytes_written_server = Arc::clone(&bytes_written);

        let (client, server) = tokio::io::duplex(64 * 1024);
        let server = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut commands = BufReader::new(read).lines();
            let login = commands.next_line().await.unwrap().unwrap();
            let tag = login.split_whitespace().next().unwrap();
            write
                .write_all(format!("{tag} OK logged in\r\n").as_bytes())
                .await
                .unwrap();

            let preflight = commands.next_line().await.unwrap().unwrap();
            let preflight_tag = preflight.split_whitespace().next().unwrap();
            write
                .write_all(
                    format!("* 12 FETCH (UID 12 RFC822.SIZE 64)\r\n{preflight_tag} OK size\r\n")
                        .as_bytes(),
                )
                .await
                .unwrap();

            let fetch = commands.next_line().await.unwrap().unwrap();
            assert!(fetch.ends_with(&format!("UID FETCH 12 {expected_items}")));
            let header = format!("* 12 FETCH (UID 12 FLAGS () BODY[] {{{rogue_len}}}\r\n");
            if write.write_all(header.as_bytes()).await.is_err() {
                return;
            }
            let chunk = [b'z'; 16 * 1024];
            let mut remaining = rogue_len;
            while remaining > 0 {
                let to_send = usize::try_from(remaining.min(chunk.len() as u64)).unwrap();
                if write.write_all(&chunk[..to_send]).await.is_err() {
                    break;
                }
                bytes_written_server.fetch_add(to_send as u64, Ordering::Relaxed);
                remaining -= to_send as u64;
            }
        });

        let (stream, read_budget) = BoundedImapStream::new(client);
        let session = async_imap::Client::new(stream)
            .login("tester", "fixture")
            .await
            .unwrap();
        let mut imap = AsyncImapSession::new(session, read_budget);
        let err = imap.fetch_message(12).await.unwrap_err();
        assert!(
            matches!(
                err,
                MailServiceError::Transport {
                    code: "fetch_response_too_large"
                }
            ),
            "expected fetch_response_too_large, got {err:?}"
        );
        // Desynced session must be dropped so it cannot be reused.
        assert!(imap.session.is_none());
        server.await.unwrap();
        // Server stopped near the transport cap, well before the full rogue literal.
        let sent = bytes_written.load(Ordering::Relaxed);
        assert!(
            sent <= cap + 128 * 1024,
            "client must abort near transport cap ({cap}), but server wrote {sent} bytes"
        );
    }
}

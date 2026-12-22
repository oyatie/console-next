// SPDX-License-Identifier: LicenseRef-Proprietary
use async_imap::Session;
use async_imap::imap_proto::{AttributeValue, Response, Status};
use async_imap::types::{Flag, Name};
use console_comms_application::{
    ImapFetch, ImapFolder, ImapSelect, ImapSession, MAX_INBOUND_MESSAGE_BYTES, MailFuture,
    MailServiceError, SYNC_FETCH_ITEMS,
};
use console_comms_domain::FolderRole;
use futures::StreamExt;
use time::OffsetDateTime;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::parse::{self, MessageFlags};

/// An authenticated IMAP session driving one account's mailbox.
pub(super) struct AsyncImapSession<T: AsyncRead + AsyncWrite + Unpin + std::fmt::Debug> {
    // `Option` so `logout` can take ownership of the session (async-imap's logout
    // consumes `&mut self` but the Drop ordering is simplest with a take()).
    pub(super) session: Option<Session<T>>,
}

impl<T: AsyncRead + AsyncWrite + Unpin + std::fmt::Debug + Send> AsyncImapSession<T> {
    fn session_mut(&mut self) -> Result<&mut Session<T>, MailServiceError> {
        self.session.as_mut().ok_or(MailServiceError::Transport {
            code: "session_closed",
        })
    }

    // async-imap's uid_fetch stream ends at any matching tag, even NO or BAD.
    // Only tagged OK can commit a UID list, a parsed message or a terminal skip.
    async fn checked_fetch(
        &mut self,
        query: String,
        mut visit: impl FnMut(Option<u32>, &[AttributeValue<'_>]) -> Result<(), MailServiceError>,
    ) -> Result<(), MailServiceError> {
        let session = self.session_mut()?;
        let failed = || MailServiceError::Transport {
            code: "fetch_failed",
        };
        let expected = session
            .run_command(format!("UID FETCH {query}"))
            .await
            .map_err(|_| failed())?;
        let mut result = Ok(());
        loop {
            let response = session
                .read_response()
                .await
                .map_err(|_| failed())?
                .ok_or_else(failed)?;
            match response.parsed() {
                Response::Done {
                    tag,
                    status: Status::Ok,
                    ..
                } if tag == &expected => return result,
                Response::Done { .. }
                | Response::Data {
                    status: Status::Bye,
                    ..
                }
                | Response::Continue(_) => return Err(failed()),
                Response::Fetch(_, fields) if result.is_ok() => {
                    let mut ids = fields.iter().filter_map(|attr| match attr {
                        AttributeValue::Uid(id) => Some(*id),
                        _ => None,
                    });
                    let uid = ids.next();
                    // Drain the command through its tag even for an invalid message.
                    result = if uid == Some(0) || ids.next().is_some() {
                        Err(failed())
                    } else {
                        visit(uid, fields)
                    };
                }
                _ => {}
            }
        }
    }
}

impl<T: AsyncRead + AsyncWrite + Unpin + std::fmt::Debug + Send> ImapSession
    for AsyncImapSession<T>
{
    fn list_folders(&mut self) -> MailFuture<'_, Result<Vec<ImapFolder>, MailServiceError>> {
        Box::pin(async move {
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
        })
    }

    fn select<'a>(
        &'a mut self,
        imap_path: &'a str,
    ) -> MailFuture<'a, Result<ImapSelect, MailServiceError>> {
        Box::pin(async move {
            let session = self.session_mut()?;
            let mailbox =
                session
                    .select(imap_path)
                    .await
                    .map_err(|_| MailServiceError::Transport {
                        code: "select_failed",
                    })?;
            Ok(ImapSelect {
                uid_validity: mailbox.uid_validity.filter(|v| *v != 0).ok_or(
                    MailServiceError::Transport {
                        code: "missing_uid_validity",
                    },
                )?,
                uid_next: mailbox.uid_next,
                exists: mailbox.exists,
            })
        })
    }

    fn uids_since(
        &mut self,
        since_uid: u32,
        limit: u32,
    ) -> MailFuture<'_, Result<Vec<u32>, MailServiceError>> {
        Box::pin(async move {
            if limit == 0 || since_uid == u32::MAX {
                return Ok(Vec::new());
            }
            // A server may return unordered results, or the highest existing UID
            // when the requested range starts beyond it.
            let mut uids = std::collections::BTreeSet::new();
            self.checked_fetch(format!("{}:* (UID)", since_uid + 1), |uid, _| {
                if let Some(uid) = uid.filter(|uid| *uid > since_uid) {
                    uids.insert(uid);
                    if uids.len() > limit as usize {
                        uids.pop_last();
                    }
                }
                Ok(())
            })
            .await?;
            Ok(uids.into_iter().collect())
        })
    }

    fn fetch_message(&mut self, uid: u32) -> MailFuture<'_, Result<ImapFetch, MailServiceError>> {
        Box::pin(async move {
            let mut outcome = None;
            let mut seen_uid = false;
            self.checked_fetch(format!("{uid} {SYNC_FETCH_ITEMS}"), |id, fields| {
                seen_uid |= id == Some(uid);
                // Servers may send unrelated flag updates alongside the literal.
                if !fields.iter().any(|field| {
                    matches!(
                        field,
                        AttributeValue::BodySection { .. } | AttributeValue::Rfc822(_)
                    )
                }) {
                    return Ok(());
                }
                if id != Some(uid) {
                    return Err(MailServiceError::Transport { code: "wrong_uid" });
                }
                if outcome.is_some() {
                    return Err(MailServiceError::Transport {
                        code: "duplicate_fetch_response",
                    });
                }
                outcome = Some(fetch_outcome(uid, fields)?);
                Ok(())
            })
            .await?;
            // The command succeeded, so a missing body is this message's, not the account's.
            match outcome {
                Some(message) => Ok(message),
                None if seen_uid => Ok(ImapFetch::Malformed),
                None => Ok(ImapFetch::Vanished),
            }
        })
    }

    fn logout(&mut self) -> MailFuture<'_, ()> {
        Box::pin(async move {
            if let Some(mut session) = self.session.take() {
                let _ = session.logout().await;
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

/// Interpret one partial body. The server-delivered literal is authoritative: a
/// reported RFC822.SIZE may be an estimate, and the partial fetch already returns
/// one sentinel octet past the limit for a larger message.
fn fetch_outcome(uid: u32, fields: &[AttributeValue<'_>]) -> Result<ImapFetch, MailServiceError> {
    let mut flags = MessageFlags::default();
    let mut internal = None;
    let mut body: Option<&[u8]> = None;
    for field in fields {
        match field {
            AttributeValue::BodySection {
                section: None,
                index: None | Some(0),
                data: Some(bytes),
            }
            | AttributeValue::Rfc822(Some(bytes))
                if body.is_none() =>
            {
                body = Some(bytes.as_ref())
            }
            // A NIL body, as servers answer for a message being expunged.
            AttributeValue::BodySection {
                section: None,
                index: None | Some(0),
                data: None,
            }
            | AttributeValue::Rfc822(None)
                if body.is_none() =>
            {
                return Ok(ImapFetch::Malformed);
            }
            AttributeValue::BodySection { .. } | AttributeValue::Rfc822(_) => {
                return Err(MailServiceError::Transport {
                    code: "invalid_fetch_response",
                });
            }
            AttributeValue::Flags(values) => {
                for value in values {
                    match Flag::from(value.as_ref()) {
                        Flag::Seen => flags.seen = true,
                        Flag::Flagged => flags.flagged = true,
                        Flag::Answered => flags.answered = true,
                        Flag::Draft => flags.draft = true,
                        _ => {}
                    }
                }
            }
            AttributeValue::InternalDate(value) => {
                let format = time::macros::format_description!(
                    "[day padding:none]-[month repr:short case_sensitive:false]-[year] [hour]:[minute]:[second] [offset_hour sign:mandatory][offset_minute]"
                );
                internal = OffsetDateTime::parse(value.trim_start(), format).ok();
            }
            _ => {}
        }
    }
    let Some(body) = body else {
        return Ok(ImapFetch::Malformed);
    };
    if body.len() > MAX_INBOUND_MESSAGE_BYTES {
        return Ok(ImapFetch::Oversized);
    }
    Ok(parse::parse_message(uid, flags, internal, body)
        .map_or(ImapFetch::Malformed, |m| ImapFetch::Message(Box::new(m))))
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

    /// Feed a scripted IMAP peer one response and tagged completion per request.
    async fn scripted_mailbox(
        replies: &'static [(&'static str, &'static str)],
    ) -> (
        AsyncImapSession<tokio::io::DuplexStream>,
        tokio::task::JoinHandle<()>,
    ) {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        let (client, server) = tokio::io::duplex(2048);
        let mailbox = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(server);
            let mut commands = BufReader::new(read).lines();
            for (response, status) in std::iter::once(("", "OK")).chain(replies.iter().copied()) {
                let command = commands.next_line().await.unwrap().unwrap();
                let tag = command.split_whitespace().next().unwrap();
                write
                    .write_all(format!("{response}{tag} {status} done\r\n").as_bytes())
                    .await
                    .unwrap();
            }
        });
        let session = async_imap::Client::new(client)
            .login("tester", "fixture")
            .await
            .unwrap();
        (
            AsyncImapSession {
                session: Some(session),
            },
            mailbox,
        )
    }

    #[tokio::test]
    async fn failed_fetch_cannot_commit_an_empty_or_partial_result() {
        let (mut imap, mailbox) = scripted_mailbox(&[
            ("", "NO"),
            ("", "BAD"),
            ("* 1 FETCH (UID 3 RFC822.SIZE 50000000 BODY[]<0> {1}\r\nx)\r\n", "NO"),
            ("* 2 FETCH (UID 42)\r\n", "BAD"),
            ("* 3 FETCH (UID 4 FLAGS (\\Seen))\r\n", "OK"),
            ("* 4 FETCH (UID 5 RFC822.SIZE 1 BODY[]<1> {1}\r\nx)\r\n", "OK"),
            ("* 5 FETCH (UID 6 FLAGS (\\Seen \\Flagged) INTERNALDATE \" 1-Dec-2026 09:00:00 +0900\" RFC822.SIZE 16 BODY[]<0> {16}\r\nSubject: A\r\n\r\nHi)\r\n", "OK"),
        ]).await;
        for uid in 1..=3 {
            assert!(matches!(
                imap.fetch_message(uid).await,
                Err(MailServiceError::Transport {
                    code: "fetch_failed"
                })
            ));
        }
        assert!(matches!(
            imap.uids_since(0, 10).await,
            Err(MailServiceError::Transport { .. })
        ));
        assert!(matches!(
            imap.fetch_message(4).await,
            Ok(ImapFetch::Malformed)
        ));
        assert!(matches!(
            imap.fetch_message(5).await,
            Err(MailServiceError::Transport {
                code: "invalid_fetch_response"
            })
        ));
        let ImapFetch::Message(message) = imap.fetch_message(6).await.unwrap() else {
            panic!("expected the complete message after tagged OK");
        };
        assert_eq!(message.subject, "A");
        assert!(message.seen && message.flagged);
        assert_eq!(
            message.received_at,
            time::macros::datetime!(2026-12-01 00:00 UTC)
        );
        mailbox.await.unwrap();
    }

    #[tokio::test]
    async fn the_literal_decides_size_and_completeness() {
        // One octet past the limit, the partial fetch's sentinel.
        let oversized: &'static str = Box::leak(
            format!(
                "* 1 FETCH (UID 1 BODY[]<0> {{{n}}}\r\n{})\r\n",
                "x".repeat(MAX_INBOUND_MESSAGE_BYTES + 1),
                n = MAX_INBOUND_MESSAGE_BYTES + 1
            )
            .into_boxed_str(),
        );
        let replies: &'static [(&'static str, &'static str)] = Box::leak(Box::new([
            (oversized, "OK"),
            ("", "OK"),
            // Exchange reports an estimated size unless exact sizes are enabled.
            (
                "* 3 FETCH (UID 3 RFC822.SIZE 99 BODY[]<0> {16}\r\nSubject: A\r\n\r\nHi)\r\n",
                "OK",
            ),
            (
                "* 4 FETCH (UID 4 BODY[]<0> {16}\r\nSubject: B\r\n\r\nHi)\r\n",
                "OK",
            ),
            // The command succeeds but this message has no readable body.
            ("* 5 FETCH (UID 5 RFC822.SIZE 4)\r\n", "OK"),
            ("* 6 FETCH (UID 6 BODY[]<0> NIL)\r\n", "OK"),
            // The connection ends inside the literal, so the framing is lost.
            ("* 7 FETCH (UID 7 BODY[]<0> {64}\r\nSubject: C\r\n", "OK"),
        ]));
        let (mut imap, mailbox) = scripted_mailbox(replies).await;
        assert!(matches!(
            imap.fetch_message(1).await,
            Ok(ImapFetch::Oversized)
        ));
        assert!(matches!(
            imap.fetch_message(2).await,
            Ok(ImapFetch::Vanished)
        ));
        for (uid, subject) in [(3, "A"), (4, "B")] {
            let Ok(ImapFetch::Message(message)) = imap.fetch_message(uid).await else {
                panic!("expected the complete literal of UID {uid} to be accepted");
            };
            assert_eq!(message.subject, subject);
        }
        // Recorded for this message alone, so the cursor moves past it.
        for uid in 5..=6 {
            assert!(matches!(
                imap.fetch_message(uid).await,
                Ok(ImapFetch::Malformed)
            ));
        }
        // Retryable: nothing is committed and the cursor stays on this UID.
        assert!(matches!(
            imap.fetch_message(7).await,
            Err(MailServiceError::Transport {
                code: "fetch_failed"
            })
        ));
        mailbox.await.unwrap();
    }

    #[tokio::test]
    async fn attachment_folder_fetches_ordered_individual_bodies() {
        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        // 22 individually valid 24 MiB parts exceed a 512 MiB worker in aggregate.
        // Stream the fixture so the mock mailbox does not hold the batch either.
        assert!(SYNC_FETCH_ITEMS.ends_with(&format!(
            "BODY.PEEK[]<0.{}>)",
            MAX_INBOUND_MESSAGE_BYTES + 1
        )));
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
            for uid in 1..=MESSAGES {
                let fetch = commands.next_line().await.unwrap().unwrap();
                assert!(fetch.ends_with(&format!("UID FETCH {uid} {SYNC_FETCH_ITEMS}")));
                let tag = fetch.split_whitespace().next().unwrap();
                let size = head.len() + PART_BYTES + tail.len();
                write
                    .write_all(
                        format!("* {uid} FETCH (UID {uid} FLAGS () RFC822.SIZE {size} BODY[]<0> {{{size}}}\r\n")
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

        let session = async_imap::Client::new(client)
            .login("tester", "fixture")
            .await
            .unwrap();
        let mut imap = AsyncImapSession {
            session: Some(session),
        };
        let uids = imap.uids_since(0, MESSAGES).await.unwrap();
        assert_eq!(uids, (1..=MESSAGES).collect::<Vec<_>>());
        for uid in uids {
            let ImapFetch::Message(message) = imap.fetch_message(uid).await.unwrap() else {
                panic!("expected a complete message");
            };
            assert_eq!(message.imap_uid, uid);
            assert_eq!(message.attachments.len(), 1);
            assert_eq!(message.attachments[0].bytes.len(), PART_BYTES);
        }
        server.await.unwrap();
    }
}

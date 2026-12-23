// SPDX-License-Identifier: LicenseRef-Proprietary
//! The draft verbs' commands, and the draft table's CHECKs answered as the
//! author's input to correct: a CHECK violation itself reads as a policy
//! refusal (`forbidden`).

use console_kernel_core::{KernelError, UserId};
use console_platform_authz::cedar_pbac::authoring::{NoCodeBlocks, ReviewDecision};
use uuid::Uuid;

pub struct CreateDraftCommand {
    pub actor: UserId,
    pub draft_key: String,
    pub title: String,
    pub author_note: Option<String>,
    pub blocks: NoCodeBlocks,
}

pub struct UpdateDraftCommand {
    pub actor: UserId,
    pub draft_id: Uuid,
    pub expected_updated_at: Option<time::OffsetDateTime>,
    pub title: Option<String>,
    pub author_note: Option<String>,
    pub blocks: NoCodeBlocks,
}

pub struct ReviewDraftCommand {
    pub reviewer: UserId,
    pub draft_id: Uuid,
    pub expected_updated_at: Option<time::OffsetDateTime>,
    pub decision: ReviewDecision,
    pub note: Option<String>,
}

impl CreateDraftCommand {
    pub(super) fn check(&self) -> Result<(), KernelError> {
        draft_fields(
            Some(self.draft_key.trim()),
            Some(self.title.trim()),
            self.author_note.as_deref(),
        )
    }
}

impl UpdateDraftCommand {
    pub(super) fn check(&self) -> Result<(), KernelError> {
        draft_fields(
            None,
            self.title.as_deref().map(str::trim),
            self.author_note.as_deref(),
        )
    }
}

impl ReviewDraftCommand {
    pub(super) fn check(&self) -> Result<(), KernelError> {
        if self
            .note
            .as_deref()
            .is_some_and(|note| note.chars().count() > 1000)
        {
            return Err(KernelError::validation(
                "review note must be at most 1000 characters",
            ));
        }
        Ok(())
    }
}

fn draft_fields(
    draft_key: Option<&str>,
    title: Option<&str>,
    author_note: Option<&str>,
) -> Result<(), KernelError> {
    let segment = |s: &str| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    if draft_key.is_some_and(|key| key.split('.').count() < 2 || !key.split('.').all(segment)) {
        return Err(KernelError::validation(
            "draft key must be two or more dot-separated segments of a-z, 0-9 and _",
        ));
    }
    if title.is_some_and(|title| !(1..=120).contains(&title.chars().count())) {
        return Err(KernelError::validation(
            "draft title must be 1 to 120 characters",
        ));
    }
    if author_note.is_some_and(|note| note.chars().count() > 512) {
        return Err(KernelError::validation(
            "author note must be at most 512 characters",
        ));
    }
    Ok(())
}

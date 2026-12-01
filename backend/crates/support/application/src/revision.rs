// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[derive(Debug, Clone)]
pub struct ReclassifyTicket {
    pub expected_updated_at: Timestamp,
    pub category: TicketCategory,
    pub priority: TicketPriority,
    pub reason: String,
}
#[derive(Debug, Clone)]
pub struct CorrectComment {
    pub comment_id: SupportTicketCommentId,
    pub expected_revision: i64,
    pub body: String,
    pub reason: String,
}
#[derive(Debug, Clone)]
pub struct RevisionActor {
    pub ticket_id: SupportTicketId,
    pub actor: UserId,
    pub trace: TraceContext,
    pub now: Timestamp,
}

#[derive(Debug, Serialize)]
pub struct RevisionPage {
    pub items: Vec<TicketRevision>,
    pub next_offset: Option<i64>,
}
#[derive(Debug, Serialize)]
pub struct TicketRevision {
    pub kind: String,
    pub revision: i64,
    pub actor_name: Option<String>,
    pub reason: String,
    #[serde(with = "time::serde::rfc3339")]
    pub occurred_at: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_category: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_priority: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_priority: Option<String>,
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub old_due_at: Option<Timestamp>,
    #[serde(
        with = "time::serde::rfc3339::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub new_due_at: Option<Timestamp>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub original_body: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrected_body: Option<String>,
}

use crate::*;

#[derive(Debug, Clone)]
pub struct CreateOrgChange {
    pub kind: OrgChangeKind,
    pub target: OrgChangeTarget,
    pub effective_date: Date,
    pub reason: String,
    pub proposal: Vec<OrgProposalOp>,
    pub supersedes_id: Option<Uuid>,
    pub idempotency_key: String,
    pub fingerprint_input: Value,
}

#[derive(Debug, Clone, Default)]
pub struct DraftPatch {
    pub kind: Option<OrgChangeKind>,
    pub effective_date: Option<Date>,
    pub reason: Option<String>,
    pub proposal: Option<Vec<OrgProposalOp>>,
    pub expected_version: Option<String>,
}

/// What the drafter saw and confirmed before submitting. Empty for a client that sends
/// neither, whose submission is judged on the current state alone.
#[derive(Debug, Clone, Default)]
pub struct SubmitCheck {
    pub receipt: Option<String>,
    pub acknowledged: Vec<String>,
    /// The caller reads org changes only as far as its own grants reach.
    pub confined: bool,
}

#[derive(Debug, Clone, Default)]
pub struct ListFilter {
    pub target_ref: Option<String>,
    pub effective_from: Option<Date>,
    pub effective_to: Option<Date>,
    /// Any of these statuses; empty means no status filter.
    pub statuses: Vec<OrgChangeStatus>,
    pub drafted_by: Option<Uuid>,
    pub kind: Option<OrgChangeKind>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
    /// A reader confined to its own `org_change_read` grants: only requests
    /// whose every node those grants reach are listed and counted.
    pub confined_to: Option<UserId>,
}

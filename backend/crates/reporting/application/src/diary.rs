// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkDiaryQuery {
    pub actor: UserId,
    pub date: Date,
    pub audience: console_kernel_core::BranchAudience,
    pub trace: TraceContext,
    pub occurred_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkDiaryUpdateCommand {
    pub expected_updated_at: Option<Timestamp>,
    pub actor: UserId,
    pub date: Date,
    pub audience: console_kernel_core::BranchAudience,
    pub body: WorkDiaryBody,
    pub trace: TraceContext,
    pub occurred_at: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkDiaryConfirmCommand {
    pub expected_updated_at: Option<Timestamp>,
    pub actor: UserId,
    pub date: Date,
    pub audience: console_kernel_core::BranchAudience,
    pub trace: TraceContext,
    pub occurred_at: Timestamp,
}

// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::KernelError;
use serde::{Deserialize, Serialize};

/// The lifecycle status of a leave request.
///
/// The database admits a new `Returned` or `Rejected` only where the request asks for more
/// days than are left; rows decided before the Labor Standards Act §60 guardrail carry them too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaveStatus {
    Pending,
    Approved,
    /// Timing-change consultation opened under the §60⑤ proviso — the lawful
    /// non-approve outcome. The request row is terminal for ledger purposes;
    /// the worker records a chosen alternate timing on the consult
    /// ([`crate::consult`]) and
    /// refiles from that proposal.
    TimeChangeConsult,
    /// Sent back because it asks for more days than are left.
    Returned,
    /// Refused because it asks for more days than are left.
    Rejected,
    /// Taken back by its requester before anybody decided it; no list names it.
    Withdrawn,
}

impl LeaveStatus {
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Approved => "approved",
            Self::TimeChangeConsult => "time_change_consult",
            Self::Returned => "returned",
            Self::Rejected => "rejected",
            Self::Withdrawn => "withdrawn",
        }
    }

    pub fn parse(value: &str) -> Result<Self, KernelError> {
        match value {
            "pending" => Ok(Self::Pending),
            "approved" => Ok(Self::Approved),
            "time_change_consult" => Ok(Self::TimeChangeConsult),
            "returned" => Ok(Self::Returned),
            "rejected" => Ok(Self::Rejected),
            "withdrawn" => Ok(Self::Withdrawn),
            other => Err(KernelError::validation(format!(
                "unknown leave status: {other}"
            ))),
        }
    }
}

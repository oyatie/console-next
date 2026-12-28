// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{BranchScope, Timestamp, TraceContext, UserId};
use serde::{Deserialize, Serialize};

/// Deactivate (soft-disable) a user. Sign-in is gated on `is_active`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeactivateUserCommand {
    pub actor: UserId,
    /// Where the actor manages logins; asked on the locked account.
    pub scope: BranchScope,
    pub user_id: UserId,
    pub trace: TraceContext,
    pub occurred_at: Timestamp,
}

/// Reactivate a previously archived user. Credentials are not recreated here;
/// a reactivated account without passkeys returns to `PENDING_SETUP`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActivateUserCommand {
    pub actor: UserId,
    /// Where the actor manages logins; asked on the locked account.
    pub scope: BranchScope,
    pub user_id: UserId,
    pub trace: TraceContext,
    pub occurred_at: Timestamp,
}

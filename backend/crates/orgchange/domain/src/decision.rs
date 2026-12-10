// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::StepDecision;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Default)]
pub struct StepDecisionCommand {
    pub approved: bool,
    /// When true, returns the request to the drafter for revision instead of rejecting.
    pub returned: bool,
    pub memo: Option<String>,
    pub expected_version: Option<String>,
    pub through_step: Option<Uuid>,
    pub step_up: Option<serde_json::Value>,
    /// The catalog reason of a rejection or return, validated by the caller;
    /// its note is `memo`. Never kept on an approval.
    pub reason_code: Option<String>,
    /// The approvals console verified a fresh passkey step-up for this decision.
    /// Set by server code only; no wire body carries it.
    pub step_up_verified: bool,
    /// The decider confirmed deciding alone through the sole-holder fallback.
    pub sole_holder_acknowledged: bool,
}

impl StepDecisionCommand {
    #[must_use]
    pub const fn effective_decision(&self) -> StepDecision {
        if self.returned {
            StepDecision::Returned
        } else if self.approved {
            StepDecision::Approved
        } else {
            StepDecision::Rejected
        }
    }
}

/// A read-time token: partial step decisions change it even before status changes.
#[must_use]
pub fn decision_version(
    updated_at: OffsetDateTime,
    latest_decision: Option<OffsetDateTime>,
) -> String {
    updated_at
        .max(latest_decision.unwrap_or(updated_at))
        .unix_timestamp_nanos()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_tracks_each_decision_and_cancellation_but_not_unrelated_rows() {
        let submitted = OffsetDateTime::UNIX_EPOCH;
        let first = submitted + time::Duration::seconds(1);
        let second = first + time::Duration::seconds(1);
        let cancelled = second + time::Duration::seconds(1);
        let v = decision_version(submitted, None);
        assert_eq!(v, decision_version(submitted, None));
        assert_ne!(v, decision_version(submitted, Some(first)));
        assert_ne!(
            decision_version(submitted, Some(first)),
            decision_version(submitted, Some(second))
        );
        assert_ne!(
            decision_version(submitted, Some(second)),
            decision_version(cancelled, Some(second))
        );
        assert_eq!(
            decision_version(cancelled, Some(second)),
            decision_version(cancelled, None)
        );
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! A decision on an approval document, as the client sends it.
use console_platform_auth::StepUpAssertionRequest;
use serde::Deserialize;
use serde_json::Value;

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub(super) enum Decision {
    Approve,
    Reject,
    Return,
    /// Ask a leave applicant for another time; the opinion is the message they read.
    TimeChange,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DecisionRequest {
    pub decision: Decision,
    pub seen_fingerprint: String,
    #[serde(default)]
    pub opinion: String,
    pub reason_code: Option<String>,
    pub note: Option<String>,
    #[serde(default)]
    pub step_up: Option<StepUpAssertionRequest>,
    /// The only holder approving acknowledges the exception the approval records.
    #[serde(default)]
    pub sole_holder_acknowledged: bool,
    /// The only holder's passkey step-up, bound to the consent the document offered.
    #[serde(default)]
    pub sole_holder_step_up: Option<Value>,
}

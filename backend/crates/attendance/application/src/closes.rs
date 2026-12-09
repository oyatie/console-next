// SPDX-License-Identifier: LicenseRef-Proprietary
use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloseMonth {
    pub month: String,
    pub branch_scope: Option<Uuid>,
    pub attest: bool,
    #[serde(default)]
    pub second_attestation_id: Option<Uuid>,
}

impl CloseMonth {
    #[must_use]
    pub fn attested(month: impl Into<String>, branch_scope: Option<Uuid>) -> Self {
        Self {
            month: month.into(),
            branch_scope,
            attest: true,
            second_attestation_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmendClose {
    pub close_id: Uuid,
    pub reason: String,
    pub detail: String,
    pub reference: Option<String>,
    pub idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloseChecks {
    pub open_exceptions: i64,
    pub pending_leave: i64,
    pub already_closed: bool,
}

impl CloseChecks {
    #[must_use]
    pub const fn ready(&self) -> bool {
        self.open_exceptions == 0 && !self.already_closed
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloseCheckRead {
    pub key: String,
    pub ok: bool,
    pub warn: Option<bool>,
    pub note: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CloseAmendmentRead {
    pub id: Uuid,
    pub reason: String,
    pub actor: Uuid,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloseAttestationRead {
    pub id: Uuid,
    pub month: Date,
    pub branch_id: Option<Uuid>,
    pub attested_by: Uuid,
    pub state_digest: String,
    pub attested_at: OffsetDateTime,
    pub expires_at: OffsetDateTime,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CloseStepUpBindingRead {
    pub action_kind: String,
    pub object_id: Uuid,
    pub reason_key: String,
    pub payload_hash: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonthCloseRead {
    pub id: Uuid,
    pub month: Date,
    pub branch_id: Option<Uuid>,
    pub checks: Vec<CloseCheckRead>,
    pub attested_by: Uuid,
    pub attested_at: OffsetDateTime,
    pub period_lock_id: Option<Uuid>,
    pub closed_at: OffsetDateTime,
    pub amendments: Vec<CloseAmendmentRead>,
    #[serde(default)]
    pub second_attester_user_id: Option<Uuid>,
    #[serde(default)]
    pub second_attestation_id: Option<Uuid>,
    #[serde(default)]
    pub close_guard_mode: Option<String>,
    #[serde(default)]
    pub step_up_receipt_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClosePreflightRead {
    pub month: Date,
    pub branch_id: Option<Uuid>,
    pub checks: Vec<CloseCheckRead>,
    pub can_close: bool,
    #[serde(default)]
    pub self_prepared: bool,
    #[serde(default)]
    pub other_close_holders: i64,
    #[serde(default)]
    pub second_person_required: bool,
    #[serde(default)]
    pub sole_holder_step_up_required: bool,
    #[serde(default)]
    pub state_digest: String,
    #[serde(default)]
    pub second_person_attestation: Option<CloseAttestationRead>,
    #[serde(default)]
    pub step_up_binding: Option<CloseStepUpBindingRead>,
}

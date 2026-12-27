//! The lifecycle event read model.

use console_hr_domain::lifecycle::classification::ClassificationColumns;
use console_hr_domain::lifecycle::signoffs::EmployeeLifecycleSignoffs;
use serde::Serialize;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Debug, Serialize)]
pub struct EmployeeLifecycleEventResponse {
    /// GET history only: absent verb means Cedar permits opening its composer.
    /// Command payload, concurrency and period guards still run at commit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action_refusals: Option<std::collections::BTreeMap<&'static str, &'static str>>,
    pub id: Uuid,
    pub employee_id: Uuid,
    pub event_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_status: Option<String>,
    pub to_status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_company: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_company: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_org_unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_org_unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_position: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_position: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expected_return_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract_end_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leave_type: Option<String>,
    /// The bulk appointment that recorded this event, when it was one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batch_id: Option<Uuid>,
    /// SCHEDULED (dated after today, KST), APPLIED, APPLY_FAILED, or CANCELLED.
    pub state: String,
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub applied_at: Option<OffsetDateTime>,
    /// APPLY_FAILED only: the refusal code and message from its date.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
    /// CANCELLED only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled_by: Option<Uuid>,
    /// The canceller's display name within the tenant (CANCELLED by hand only).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancelled_by_name: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub cancelled_at: Option<OffsetDateTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancel_reason: Option<String>,
    /// CANCELLED by a correction: the SCHEDULED event that replaced it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub superseded_by: Option<Uuid>,
    /// BW-07 reason code of a TRANSFER or PROMOTE (BW-13); `comment` is its note.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    /// PROMOTE: the catalog titles before and after (BW-13).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from_job_title_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_job_title_id: Option<Uuid>,
    /// BW-11: the event this row corrects (same type) or rescinds (RESCIND).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voids_event_id: Option<Uuid>,
    /// BW-11: the correction or RESCIND row that voided this event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voided_by: Option<Uuid>,
    /// TRANSFER (E-S3b): the workplace of the same legal entity it moves the employee to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to_workplace_id: Option<Uuid>,
    /// GROUP_TRANSFER (E-S3b): the facts recorded with the group transfer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_transfer: Option<GroupTransferView>,
    /// MR-24/25: PROMOTE `from/to_grade_id`; APPOINT `from/to_position_kind_id`,
    /// `from/to_job_id`, `from/to_job`, `from/to_job_family_id`;
    /// EMPLOYMENT_TYPE_CHANGE `from/to_employment_type` (flattened, absent
    /// fields omitted).
    #[serde(flatten)]
    pub classification: ClassificationColumns,
    pub effective_date: String,
    /// The opening event's date as entered, when the hire date was corrected since;
    /// `effective_date` then carries the corrected one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub corrected_from: Option<String>,
    /// The acquisition was already reported with the entered date: correcting it is a separate report.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub acquisition_refile: bool,
    pub comment: String,
    /// Catalog code for a system-authored line; absent on legacy and user-written notes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub comment_code: Option<String>,
    /// An exit read by somebody with no part in it: `comment` is empty and the codes are omitted.
    /// Omitted when false.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub reason_withheld: bool,
    pub signoffs: EmployeeLifecycleSignoffs,
    pub created_by: Uuid,
    /// The recorder's display name within the tenant; null when unknown.
    pub created_by_name: Option<String>,
    pub actor_kind: Option<String>,
    pub command_id: Option<Uuid>,
    #[serde(with = "time::serde::rfc3339")]
    pub created_at: time::OffsetDateTime,
}

/// The facts of a group transfer, as read back.
#[derive(Debug, Serialize)]
pub struct GroupTransferView {
    pub from_legal_entity_id: Uuid,
    pub to_legal_entity_id: Uuid,
    /// Severance pay: SETTLED or CARRIED.
    pub continuity: String,
    /// Annual leave: SETTLED or CARRIED.
    pub annual_leave_continuity: String,
    /// Length of service: RESTART or CARRIED.
    pub seniority_continuity: String,
    /// The sending legal entity's settlement case the group transfer opened
    /// (severance pay settled there).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub settlement_case_id: Option<Uuid>,
    pub group_service_start_date: String,
    pub consent_date: String,
    /// Omitted from the read-only view.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub consent_evidence_ref: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub succession_evidence_ref: Option<String>,
}

impl EmployeeLifecycleEventResponse {
    /// The read-only (`employee_directory_read` without manage) view: the
    /// leave type (ILLNESS and MATERNITY reveal health, Personal Information
    /// Protection Act Article 23) and the free-text cancel reason are omitted, and so
    /// is why somebody left unless `reads_reason`.
    pub fn redact_for_reader(mut self, reads_reason: bool) -> Self {
        let exit = matches!(
            self.event_type.as_str(),
            "TERMINATE" | "OFFBOARD" | "EXIT_REVERSAL"
        );
        if exit && !reads_reason {
            self.comment.clear();
            self.comment_code = None;
            self.reason_code = None;
            // Only a dismissal is refused on its date, so the refusal tells the reason too.
            self.failure_code = None;
            self.failure_reason = None;
            self.reason_withheld = true;
        }
        self.leave_type = None;
        self.cancel_reason = None;
        if let Some(facts) = self.group_transfer.as_mut() {
            facts.consent_evidence_ref = None;
            facts.succession_evidence_ref = None;
        }
        self
    }
}

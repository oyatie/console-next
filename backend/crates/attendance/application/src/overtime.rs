// SPDX-License-Identifier: LicenseRef-Proprietary
use console_attendance_domain::close::MonthState;
use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

time::serde::format_description!(iso_date, Date, "[year]-[month]-[day]");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OvertimeAction {
    PriorApproved,
    PriorRejected,
    PostApproved,
    NotWork,
    Cancel,
}
impl OvertimeAction {
    pub fn code(self) -> &'static str {
        match self {
            Self::PriorApproved => "PRIOR_APPROVED",
            Self::PriorRejected => "PRIOR_REJECTED",
            Self::PostApproved => "POST_APPROVED",
            Self::NotWork => "NOT_WORK",
            Self::Cancel => "CANCEL",
        }
    }
}

/// An after-work approval of the overtime still open on a declared entry, in minutes the
/// server counts, or the cancellation of one such approval.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeclaredOvertimeDecisionInput {
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub entry_id: Uuid,
    pub reason: String,
    #[serde(default)]
    pub cancels_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NonWorkEvidence {
    pub entry_id: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_ref: Option<String>,
    #[serde(
        default,
        with = "iso_date::option",
        skip_serializing_if = "Option::is_none"
    )]
    pub written_notice_on: Option<Date>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OvertimeDecisionInput {
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub from_minutes: i32,
    pub to_minutes: i32,
    pub action: OvertimeAction,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub non_work: Option<NonWorkEvidence>,
    pub cancels_id: Option<Uuid>,
}

/// What is stored where the approver gave no reason of their own.
pub const NO_NOTE: &str = "entered by approver";

/// The reason somebody wrote, for a reader.
#[must_use]
pub fn written(reason: String) -> Option<String> {
    (reason != NO_NOTE).then_some(reason)
}

/// A person-day as the caller saw it: its entry, and the minutes that a decision is about. A day
/// that no longer looks like that is left out.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OvertimeDay {
    pub employee_id: Uuid,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub entry_id: Uuid,
    pub minutes: u32,
}

/// One decision on many person-days: `POST_APPROVED` approves the minutes still open on each;
/// with `undo` the newest approvals that make up the minutes are taken back.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OvertimeDaysInput {
    pub action: OvertimeDaysAction,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub undo: bool,
    pub days: Vec<OvertimeDay>,
}

/// What one press decides; the other decisions take a window each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OvertimeDaysAction {
    PostApproved,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DayLeftOut {
    /// The caller's own day.
    Own,
    /// The caller may not decide the person's overtime.
    NotAllowed,
    MonthClosed,
    /// The work is not over yet.
    NotOver,
    /// Some of the minutes were refused before they were worked: that takes a decision of its own.
    Refused,
    /// Another entry than the caller saw: the day was corrected or removed since.
    Corrected,
    /// The same entry with other minutes than the caller saw, or a decision made elsewhere.
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OvertimeDayLeftOut {
    pub employee_id: Uuid,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub reason: DayLeftOut,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OvertimeDaysReceipt {
    pub days: u32,
    pub minutes: u32,
    pub left_out: Vec<OvertimeDayLeftOut>,
}

#[derive(Debug, Serialize)]
pub struct OvertimeDecision {
    pub id: Uuid,
    pub employee_id: Uuid,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub from_minutes: i32,
    pub to_minutes: i32,
    pub action: String,
    pub reason: Option<String>,
    pub recorded_by: Uuid,
    pub recorded_by_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub recorded_at: OffsetDateTime,
    pub cancels_id: Option<Uuid>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub non_work: Option<NonWorkEvidence>,
    pub cancelled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OvertimeEvidenceKind {
    Decision,
    ExceptionResolution,
    /// The schedule that planned the shift, made by somebody else before it began.
    Schedule,
}

/// A claimed portion of the current attendance entry, with the immutable
/// decision or schedule that authorizes it. Minutes are relative to the local work date.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OvertimeWorkSource {
    pub employee_id: Uuid,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub from_minutes: i32,
    pub to_minutes: i32,
    pub entry_id: Uuid,
    pub evidence_kind: OvertimeEvidenceKind,
    pub evidence_id: Uuid,
}

#[derive(Debug, Serialize)]
pub struct OvertimeRegister {
    pub decisions: Vec<OvertimeDecision>,
    pub sources: Vec<OvertimeSourceRow>,
    pub minutes_approvals: Vec<MinutesApprovalRead>,
    /// Whether the date takes decisions, by the workplace the person has on it.
    pub month_state: MonthState,
}

/// An approval, in minutes, of overtime typed as hours, or the cancellation of one.
#[derive(Debug, Serialize)]
pub struct MinutesApprovalRead {
    pub id: Uuid,
    pub entry_id: Uuid,
    pub minutes: i32,
    pub approver_employee_id: Option<Uuid>,
    pub reason: String,
    #[serde(with = "time::serde::rfc3339")]
    pub recorded_at: OffsetDateTime,
    pub cancels_id: Option<Uuid>,
    pub cancelled: bool,
}

/// Overtime typed as hours that payroll holds: the minutes still open on the day's declared
/// entry at the cutoff. It has no window, because none was typed.
#[derive(Debug, Serialize)]
pub struct DeclaredHoldRow {
    pub employee_id: Uuid,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub entry_id: Uuid,
    pub minutes: u32,
    pub settlement_state: &'static str,
}

#[derive(Debug, Serialize)]
pub struct OvertimeSourceRow {
    pub employee_id: Uuid,
    #[serde(with = "iso_date")]
    pub work_date: Date,
    pub entry_id: Uuid,
    pub from_minutes: u16,
    pub to_minutes: u16,
    pub attendance_category: console_attendance_domain::records::IntervalCategory,
    pub reason_code: console_attendance_domain::records::IntervalReason,
    pub recognised: bool,
    pub settlement_state: &'static str,
    pub pay_components: Vec<&'static str>,
    pub evidence_kind: Option<OvertimeEvidenceKind>,
    pub evidence_id: Option<Uuid>,
    pub prior_rejection_id: Option<Uuid>,
    pub prior_rejection_reason: Option<String>,
}

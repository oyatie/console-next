// SPDX-License-Identifier: LicenseRef-Proprietary
//! Delegation safety validation and canonical KST business-day due-date calculation.

use crate::approval_policy::{
    ApprovalDelegationInput, ApprovalDocClass, ApprovalDueMode, MAX_DELEGATION_REASON_LEN,
};
use console_kernel_core::KernelError;
use std::collections::HashSet;
use time::{Date, OffsetDateTime, Time, UtcOffset, Weekday};
use uuid::Uuid;

/// Validates a substitute-approver delegation: made by the delegator, to someone else,
/// not backdated, and within the tenant's max-days cap.
pub fn validate_delegation(
    input: &ApprovalDelegationInput,
    actor_user_id: Uuid,
    today_kst: Date,
    max_days: i64,
) -> Result<(), KernelError> {
    if input.delegator_user_id == input.delegate_user_id {
        return Err(KernelError::validation("delegator cannot delegate to self")
            .with_code("approval_delegation_self")
            .with_field("delegate_user_id"));
    }
    // Approval authority is handed over by its holder alone: nobody, an administrator
    // included, delegates another account's authority.
    if actor_user_id != input.delegator_user_id {
        return Err(KernelError::forbidden(
            "only the delegator delegates their approval authority",
        )
        .with_code("approval_delegation_not_delegator")
        .with_field("delegator_user_id"));
    }
    if input.valid_from < today_kst {
        return Err(KernelError::validation("valid_from cannot be in the past")
            .with_code("approval_delegation_backdated")
            .with_field("valid_from"));
    }
    if input.valid_to < input.valid_from {
        return Err(
            KernelError::validation("valid_to must be on or after valid_from")
                .with_code("approval_delegation_range_invalid")
                .with_field("valid_to"),
        );
    }
    let span_days = (input.valid_to - input.valid_from).whole_days() + 1;
    let limit = max_days.max(1);
    if span_days > limit {
        return Err(KernelError::validation(format!(
            "delegation span of {span_days} days exceeds maximum of {limit} days"
        ))
        .with_code("approval_delegation_max_days_exceeded")
        .with_field("valid_to"));
    }
    if input.reason.trim().chars().count() > MAX_DELEGATION_REASON_LEN {
        return Err(KernelError::validation(format!(
            "delegation reason cannot exceed {MAX_DELEGATION_REASON_LEN} characters"
        ))
        .with_code("approval_delegation_reason_too_long")
        .with_field("reason"));
    }
    if let Some(classes) = &input.doc_classes {
        if classes.is_empty() {
            return Err(
                KernelError::validation("doc_classes must be omitted or non-empty")
                    .with_code("approval_delegation_doc_classes_invalid")
                    .with_field("doc_classes"),
            );
        }
        let unique: HashSet<ApprovalDocClass> = classes.iter().copied().collect();
        if unique.len() != classes.len() {
            return Err(
                KernelError::validation("doc_classes must not contain duplicates")
                    .with_code("approval_delegation_doc_classes_invalid")
                    .with_field("doc_classes"),
            );
        }
    }
    Ok(())
}

/// Canonical KST business-day due-date calculation skipping Saturday, Sunday, and holidays.
#[must_use]
pub fn compute_step_due_date(
    start_date: Date,
    business_days: u32,
    holidays: &HashSet<Date>,
    legal_deadline: Option<Date>,
    due_mode: ApprovalDueMode,
) -> Date {
    if due_mode == ApprovalDueMode::LegalDeadline
        && let Some(deadline) = legal_deadline
    {
        return deadline;
    }
    let mut cursor = start_date;
    let mut remaining = business_days;
    while remaining > 0 {
        let Some(next) = cursor.next_day() else {
            break;
        };
        cursor = next;
        let is_weekend = matches!(cursor.weekday(), Weekday::Saturday | Weekday::Sunday);
        if !is_weekend && !holidays.contains(&cursor) {
            remaining -= 1;
        }
    }
    cursor
}

/// Canonical KST step deadline timestamp: 18:00:00 +09:00 on [`compute_step_due_date`].
#[must_use]
pub fn compute_step_due_at_kst(
    start_date: Date,
    business_days: u32,
    holidays: &HashSet<Date>,
    legal_deadline: Option<Date>,
    due_mode: ApprovalDueMode,
) -> OffsetDateTime {
    let due_date = compute_step_due_date(
        start_date,
        business_days,
        holidays,
        legal_deadline,
        due_mode,
    );
    let kst = UtcOffset::from_hms(9, 0, 0).unwrap_or(UtcOffset::UTC);
    due_date
        .with_time(Time::from_hms(18, 0, 0).unwrap_or(Time::MIDNIGHT))
        .assume_offset(kst)
}

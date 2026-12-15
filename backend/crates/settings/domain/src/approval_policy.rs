// SPDX-License-Identifier: LicenseRef-Proprietary
//! Approval policy specifications, substitute-approver delegation rules, and
//! canonical KST business-day due-date calculation.

use console_kernel_core::KernelError;
use serde::{Deserialize, Serialize};
use std::str::FromStr;
use time::Date;
use uuid::Uuid;

pub use crate::approval_policy_due::{
    compute_step_due_at_kst, compute_step_due_date, validate_delegation,
};

pub const DEFAULT_STEP_BUSINESS_DAYS: i32 = 3;
pub const MIN_STEP_BUSINESS_DAYS: i32 = 1;
pub const MAX_STEP_BUSINESS_DAYS: i32 = 30;
pub const MAX_POLICY_STEPS: usize = 20;
pub const MAX_EXPANDED_APPROVAL_STEPS: usize = 100;
pub const DEFAULT_DELEGATION_MAX_DAYS: i64 = 30;
pub const MAX_ROLE_KEY_LEN: usize = 100;
pub const MAX_DELEGATION_REASON_LEN: usize = 500;

macro_rules! wire_enum {
    (
        $vis:vis enum $name:ident ($rename:literal, $code:literal, $field:literal, $label:literal) {
            $($variant:ident => $wire:literal),+ $(,)?
        }
    ) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(rename_all = $rename)]
        $vis enum $name {
            $($variant,)+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$(Self::$variant,)+];

            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $wire,)+
                }
            }
        }

        impl FromStr for $name {
            type Err = KernelError;

            fn from_str(raw: &str) -> Result<Self, Self::Err> {
                match raw {
                    $($wire => Ok(Self::$variant),)+
                    _ => Err(KernelError::validation(format!("unknown {}: {raw}", $label))
                        .with_code($code)
                        .with_field($field)),
                }
            }
        }
    };
}

wire_enum! {
    pub enum ApprovalDocClass ("snake_case", "approval_doc_class_invalid", "doc_class", "approval document class") {
        OrgStructure => "org_structure",
        PayrollRun => "payroll_run",
        Leave => "leave",
        AttendanceClose => "attendance_close",
        PeopleCorrection => "people_correction",
        Exit => "exit",
        Appointment => "appointment",
        General => "general",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApprovalDueMode {
    LegalDeadline,
    BusinessDays,
}

impl ApprovalDueMode {
    pub const ALL: &'static [Self] = &[Self::LegalDeadline, Self::BusinessDays];

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LegalDeadline => "LEGAL_DEADLINE",
            Self::BusinessDays => "BUSINESS_DAYS",
        }
    }
}

impl FromStr for ApprovalDueMode {
    type Err = KernelError;

    fn from_str(raw: &str) -> Result<Self, Self::Err> {
        match raw {
            "LEGAL_DEADLINE" => Ok(Self::LegalDeadline),
            "BUSINESS_DAYS" => Ok(Self::BusinessDays),
            _ => Err(KernelError::validation(format!("unknown due mode: {raw}"))
                .with_code("approval_policy_due_mode_invalid")
                .with_field("due_mode")),
        }
    }
}

wire_enum! {
    pub enum ApprovalStepKind ("SCREAMING_SNAKE_CASE", "approval_policy_step_kind_invalid", "steps", "step kind") {
        Approve => "APPROVE",
        Agree => "AGREE",
        Reference => "REFERENCE",
    }
}

wire_enum! {
    pub enum ApprovalResolverKind ("SCREAMING_SNAKE_CASE", "approval_policy_resolver_invalid", "steps", "resolver kind") {
        OrgUnitHead => "ORG_UNIT_HEAD",
        ParentUnitHead => "PARENT_UNIT_HEAD",
        WorkplaceHead => "WORKPLACE_HEAD",
        GrantHolder => "GRANT_HOLDER",
        NamedUser => "NAMED_USER",
    }
}

wire_enum! {
    pub enum CoHeadRule ("SCREAMING_SNAKE_CASE", "approval_policy_co_head_rule_invalid", "steps", "co-head rule") {
        Any => "ANY",
        All => "ALL",
    }
}

impl ApprovalDocClass {
    #[must_use]
    pub const fn default_due_mode(self) -> ApprovalDueMode {
        match self {
            Self::PayrollRun | Self::Exit | Self::AttendanceClose => ApprovalDueMode::LegalDeadline,
            Self::OrgStructure
            | Self::Leave
            | Self::PeopleCorrection
            | Self::Appointment
            | Self::General => ApprovalDueMode::BusinessDays,
        }
    }

    #[must_use]
    pub fn default_policy(self) -> ApprovalPolicySpec {
        ApprovalPolicySpec {
            doc_class: self,
            due_mode: self.default_due_mode(),
            default_step_business_days: DEFAULT_STEP_BUSINESS_DAYS,
            allow_return: true,
            allow_delegation: true,
            steps: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalPolicyStepSpec {
    pub step_order: i32,
    pub step_kind: ApprovalStepKind,
    pub resolver_kind: ApprovalResolverKind,
    pub role_key: Option<String>,
    pub user_id: Option<Uuid>,
    pub business_days_override: Option<i32>,
    pub allow_acting_head: bool,
    pub co_head_rule: CoHeadRule,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalPolicySpec {
    pub doc_class: ApprovalDocClass,
    pub due_mode: ApprovalDueMode,
    pub default_step_business_days: i32,
    pub allow_return: bool,
    pub allow_delegation: bool,
    pub steps: Vec<ApprovalPolicyStepSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalDelegationInput {
    pub delegator_user_id: Uuid,
    pub delegate_user_id: Uuid,
    pub doc_classes: Option<Vec<ApprovalDocClass>>,
    pub valid_from: Date,
    pub valid_to: Date,
    pub reason: String,
}

/// Validates an approval policy specification before persistence.
pub fn validate_policy_spec(spec: &ApprovalPolicySpec) -> Result<(), KernelError> {
    if !(MIN_STEP_BUSINESS_DAYS..=MAX_STEP_BUSINESS_DAYS).contains(&spec.default_step_business_days)
    {
        return Err(
            KernelError::validation("default_step_business_days must be between 1 and 30")
                .with_code("approval_policy_business_days_invalid")
                .with_field("default_step_business_days"),
        );
    }
    // No steps keeps the built-in route; steps that only inform would route nobody.
    if !spec.steps.is_empty()
        && !spec.steps.iter().any(|s| {
            matches!(
                s.step_kind,
                ApprovalStepKind::Approve | ApprovalStepKind::Agree
            )
        })
    {
        return Err(KernelError::validation(
            "a policy with steps needs at least one APPROVE or AGREE step",
        )
        .with_code("approval_policy_no_decision_step")
        .with_field("steps"));
    }
    if spec.steps.len() > MAX_POLICY_STEPS {
        return Err(KernelError::validation(format!(
            "approval policy cannot exceed {MAX_POLICY_STEPS} steps"
        ))
        .with_code("approval_policy_steps_invalid")
        .with_field("steps"));
    }
    for (idx, step) in spec.steps.iter().enumerate() {
        let expected = i32::try_from(idx + 1).map_err(|_| {
            KernelError::validation("step count overflow")
                .with_code("approval_policy_step_order_invalid")
                .with_field("steps")
        })?;
        if step.step_order != expected {
            return Err(
                KernelError::validation("step_order must be contiguous starting at 1")
                    .with_code("approval_policy_step_order_invalid")
                    .with_field("steps"),
            );
        }
        // An org change routes deciders only: nothing would ever tell a reader on its route.
        if spec.doc_class == ApprovalDocClass::OrgStructure
            && matches!(step.step_kind, ApprovalStepKind::Reference)
        {
            return Err(KernelError::validation(
                "org-change routes take no REFERENCE step; nothing would tell its reader",
            )
            .with_code("approval_policy_step_kind_invalid")
            .with_field("steps"));
        }
        if let Some(days) = step.business_days_override
            && !(MIN_STEP_BUSINESS_DAYS..=MAX_STEP_BUSINESS_DAYS).contains(&days)
        {
            return Err(
                KernelError::validation("business_days_override must be between 1 and 30")
                    .with_code("approval_policy_business_days_invalid")
                    .with_field("steps"),
            );
        }
        let role_key = step
            .role_key
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty());
        match step.resolver_kind {
            ApprovalResolverKind::GrantHolder => {
                if role_key.is_none()
                    || role_key.is_some_and(|k| k.chars().count() > MAX_ROLE_KEY_LEN)
                    || step.user_id.is_some()
                {
                    return Err(KernelError::validation(
                        "GRANT_HOLDER steps require a non-empty grant key and no user_id",
                    )
                    .with_code("approval_policy_grant_required")
                    .with_field("steps"));
                }
            }
            ApprovalResolverKind::NamedUser => {
                if step.user_id.is_none() || role_key.is_some() {
                    return Err(KernelError::validation(
                        "NAMED_USER steps require user_id and no role_key",
                    )
                    .with_code("approval_policy_user_required")
                    .with_field("steps"));
                }
            }
            ApprovalResolverKind::OrgUnitHead
            | ApprovalResolverKind::ParentUnitHead
            | ApprovalResolverKind::WorkplaceHead => {
                if role_key.is_some() || step.user_id.is_some() {
                    return Err(KernelError::validation(
                        "head-resolved steps must not specify role_key or user_id",
                    )
                    .with_code("approval_policy_target_disallowed")
                    .with_field("steps"));
                }
            }
        }
    }
    Ok(())
}

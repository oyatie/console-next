// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::KernelError;
use console_leave_domain::{LeaveBalanceAmount, LeaveUnits};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MICROS_PER_DAY: i64 = 1_000_000;
const LOW_BALANCE_THRESHOLD_MICROS: i64 = 2 * MICROS_PER_DAY;

/// Closed set for the balance roster's urgency/promotion bucket.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaveBalanceTone {
    /// Normal balance.
    Ok,
    /// Mostly unused balance that should be promoted for statutory use.
    Promote,
    /// Nearly exhausted balance.
    Low,
}

/// Exact integer micro-day leave balance used for all internal balance math and
/// tone classification. Converts to `f64` only at the [`LeaveBalanceView`] JSON
/// boundary so wire compatibility stays intact with zero floating-point drift.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExactLeaveBalance {
    pub grant: LeaveBalanceAmount,
    pub used: LeaveBalanceAmount,
    pub left: LeaveBalanceAmount,
}

impl ExactLeaveBalance {
    pub fn from_micros(
        grant_micros: i64,
        used_micros: i64,
        left_micros: i64,
    ) -> Result<Self, KernelError> {
        Ok(Self {
            grant: LeaveBalanceAmount::from_micros(grant_micros)?,
            used: LeaveBalanceAmount::from_micros(used_micros)?,
            left: LeaveBalanceAmount::from_micros(left_micros)?,
        })
    }

    pub fn from_grant(grant: LeaveBalanceAmount) -> Result<Self, KernelError> {
        Ok(Self {
            grant,
            used: LeaveBalanceAmount::from_micros(0)?,
            left: grant,
        })
    }

    pub fn deduct(self, units: LeaveUnits) -> Result<Self, KernelError> {
        let used_micros = self
            .used
            .micros()
            .checked_add(units.micros())
            .ok_or_else(|| KernelError::validation("leave used balance overflow"))?;
        let left_micros = self
            .left
            .micros()
            .checked_sub(units.micros())
            .ok_or_else(|| KernelError::validation("leave remaining balance overflow"))?;
        Ok(Self {
            grant: self.grant,
            used: LeaveBalanceAmount::from_micros(used_micros)?,
            left: LeaveBalanceAmount::from_micros(left_micros)?,
        })
    }

    /// Bucket a balance using exact integer arithmetic:
    /// mostly-unused (`2 * used < grant` when `grant > 0`) => `Promote`;
    /// nearly-exhausted (`left <= 2.0 days`) => `Low`; otherwise `Ok`.
    #[must_use]
    pub const fn tone(self) -> LeaveBalanceTone {
        let grant = self.grant.micros() as i128;
        let used = self.used.micros() as i128;
        if grant > 0 && used * 2 < grant {
            LeaveBalanceTone::Promote
        } else if self.left.micros() <= LOW_BALANCE_THRESHOLD_MICROS {
            LeaveBalanceTone::Low
        } else {
            LeaveBalanceTone::Ok
        }
    }

    #[must_use]
    pub fn to_view(
        self,
        employee_id: Uuid,
        name: String,
        team: Option<String>,
        target_user_id: Option<Uuid>,
        branch_id: Option<Uuid>,
    ) -> LeaveBalanceView {
        LeaveBalanceView {
            employee_id,
            name,
            team,
            grant: micros_to_boundary_f64(self.grant.micros()),
            used: micros_to_boundary_f64(self.used.micros()),
            left: micros_to_boundary_f64(self.left.micros()),
            tone: self.tone(),
            target_user_id,
            branch_id,
        }
    }
}

/// Convert exact integer micro-days to `f64` exclusively at JSON response boundaries.
#[must_use]
pub fn micros_to_boundary_f64(micros: i64) -> f64 {
    micros as f64 / MICROS_PER_DAY as f64
}

/// One employee's balance row (annual leave status per employee). `left` is derived here so the
/// client never recomputes it. `tone` mirrors the ok/promote/low bucketing so the bar color and
/// promotion flag come from the backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeaveBalanceView {
    pub employee_id: Uuid,
    pub name: String,
    pub team: Option<String>,
    pub grant: f64,
    pub used: f64,
    pub left: f64,
    /// `low` (mostly used), `promote` (mostly unused -> promotion target), or `ok`.
    pub tone: LeaveBalanceTone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_user_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_id: Option<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LeaveBalancePage {
    pub items: Vec<LeaveBalanceView>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_balance_deductions_have_zero_floating_point_drift() {
        let start =
            ExactLeaveBalance::from_grant(LeaveBalanceAmount::parse_decimal("15.0").unwrap())
                .unwrap();
        let after = start
            .deduct(LeaveUnits::parse_decimal("0.5").unwrap())
            .unwrap()
            .deduct(LeaveUnits::parse_decimal("0.25").unwrap())
            .unwrap()
            .deduct(LeaveUnits::parse_decimal("0.25").unwrap())
            .unwrap();
        assert_eq!(after.used.canonical_decimal(), "1.000000");
        assert_eq!(after.left.canonical_decimal(), "14.000000");

        let view = after.to_view(Uuid::nil(), "Kim".into(), None, None, None);
        assert_eq!(view.grant, 15.0);
        assert_eq!(view.used, 1.0);
        assert_eq!(view.left, 14.0);
        assert_eq!(view.tone, LeaveBalanceTone::Promote);

        let decimal_start =
            ExactLeaveBalance::from_grant(LeaveBalanceAmount::parse_decimal("10.0").unwrap())
                .unwrap();
        let decimal_after = decimal_start
            .deduct(LeaveUnits::parse_decimal("0.1").unwrap())
            .unwrap()
            .deduct(LeaveUnits::parse_decimal("0.2").unwrap())
            .unwrap();
        assert_eq!(decimal_after.used.canonical_decimal(), "0.300000");
        assert_eq!(decimal_after.left.canonical_decimal(), "9.700000");
        assert_eq!(
            decimal_after
                .to_view(Uuid::nil(), "Lee".into(), None, None, None)
                .left,
            9.7
        );
    }

    #[test]
    fn exact_balance_tone_uses_integer_boundaries() {
        let just_under_half =
            ExactLeaveBalance::from_micros(15_000_000, 7_499_999, 7_500_001).unwrap();
        assert_eq!(just_under_half.tone(), LeaveBalanceTone::Promote);

        let exact_half = ExactLeaveBalance::from_micros(15_000_000, 7_500_000, 7_500_000).unwrap();
        assert_eq!(exact_half.tone(), LeaveBalanceTone::Ok);

        let exact_low = ExactLeaveBalance::from_micros(15_000_000, 13_000_000, 2_000_000).unwrap();
        assert_eq!(exact_low.tone(), LeaveBalanceTone::Low);

        let just_above_low =
            ExactLeaveBalance::from_micros(15_000_000, 12_999_999, 2_000_001).unwrap();
        assert_eq!(just_above_low.tone(), LeaveBalanceTone::Ok);

        let zero_grant = ExactLeaveBalance::from_micros(0, 0, 0).unwrap();
        assert_eq!(zero_grant.tone(), LeaveBalanceTone::Low);
    }
}

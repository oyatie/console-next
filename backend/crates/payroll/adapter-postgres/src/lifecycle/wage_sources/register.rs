// SPDX-License-Identifier: LicenseRef-Proprietary
use super::LifecycleError;
use console_kernel_core::KernelError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Post-adjustment control values from the reviewed register. They never
/// participate in computing the line, including its taxes and adjustments.
#[derive(Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ExpectedRegister {
    pub gross_won: i64,
    pub deductions_won: i64,
    pub net_won: i64,
}

impl ExpectedRegister {
    pub(super) fn validate(&self) -> Result<(), LifecycleError> {
        let exact = 0..=9_007_199_254_740_991;
        if !exact.contains(&self.gross_won)
            || !exact.contains(&self.deductions_won)
            || self.gross_won.checked_sub(self.deductions_won) != Some(self.net_won)
        {
            return Err(Self::mismatch());
        }
        Ok(())
    }

    fn mismatch() -> LifecycleError {
        LifecycleError::Refused(
            KernelError::validation(
                "check final gross, deductions and net against the register before recalculating",
            )
            .with_code("payroll_register_mismatch"),
        )
    }

    pub(in crate::lifecycle) fn from_source(
        source: Option<&Value>,
    ) -> Result<Option<Self>, LifecycleError> {
        source
            .and_then(|value| value.get("expected_register"))
            .map(|control| serde_json::from_value(control.clone()).map_err(|_| Self::mismatch()))
            .transpose()
    }

    pub(in crate::lifecycle) fn verify(
        &self,
        gross_won: i64,
        deductions_won: i64,
        net_won: i64,
    ) -> Result<(), LifecycleError> {
        self.validate()?;
        let actual = Self {
            gross_won,
            deductions_won,
            net_won,
        };
        if *self != actual {
            return Err(Self::mismatch());
        }
        Ok(())
    }
}

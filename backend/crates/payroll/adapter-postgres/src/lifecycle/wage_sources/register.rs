// SPDX-License-Identifier: LicenseRef-Proprietary
use super::LifecycleError;
use crate::exports::{LedgerDeductions, ledger_deductions::itemize_lines};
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
    #[serde(
        default,
        deserialize_with = "super::earnings::provided",
        skip_serializing_if = "Option::is_none"
    )]
    pub deductions: Option<LedgerDeductions>,
}

// Line blockers of a calculation that differs from the reviewed register.
const TOTALS: &str = "REGISTER_MISMATCH";
const SPLIT: &str = "REGISTER_DEDUCTIONS_MISMATCH";

/// Why an upload is refused whose employee would keep these line blockers.
pub(super) fn refusal(blockers: &str) -> LifecycleError {
    let (message, code) = match blockers {
        TOTALS => (
            "check final gross, deductions and net against the register before recalculating",
            "payroll_register_mismatch",
        ),
        SPLIT => (
            "check each deduction against the reviewed register",
            "payroll_register_deductions_mismatch",
        ),
        _ => return LifecycleError::Validation(blockers.to_owned()),
    };
    LifecycleError::Refused(KernelError::validation(message).with_code(code))
}

impl ExpectedRegister {
    pub(super) fn validate(&self) -> Result<(), &'static str> {
        let exact = 0..=9_007_199_254_740_991;
        if !exact.contains(&self.gross_won)
            || !exact.contains(&self.deductions_won)
            || self.gross_won.checked_sub(self.deductions_won) != Some(self.net_won)
        {
            return Err(TOTALS);
        }
        if let Some(split) = self.deductions {
            let columns = [
                split.national_pension_won,
                split.health_insurance_won,
                split.long_term_care_won,
                split.employment_insurance_won,
                split.income_tax_won,
                split.local_income_tax_won,
                split.provisional_settlement_won,
                split.other_deductions_won,
            ];
            if columns
                .iter()
                .any(|n| n.unsigned_abs() > 9_007_199_254_740_991)
                || columns.into_iter().map(i128::from).sum::<i128>()
                    != i128::from(self.deductions_won)
            {
                return Err(SPLIT);
            }
        }
        Ok(())
    }

    pub(in crate::lifecycle) fn deducts_pension(register: Option<&Self>) -> bool {
        register
            .and_then(|register| register.deductions)
            .is_some_and(|split| split.national_pension_won > 0)
    }

    pub(super) fn retained(previous: &Value, replacement: Option<&Self>) -> bool {
        let Some(prior) = previous.get("expected_register") else {
            return true;
        };
        replacement
            .is_some_and(|next| prior.get("deductions").is_none() || next.deductions.is_some())
    }

    pub(super) fn from_source(source: Option<&Value>) -> Result<Option<Self>, &'static str> {
        source
            .and_then(|value| value.get("expected_register"))
            .map(|control| serde_json::from_value(control.clone()).map_err(|_| TOTALS))
            .transpose()
    }

    pub(in crate::lifecycle) fn verify(
        &self,
        gross_won: i64,
        deductions_won: i64,
        net_won: i64,
        deductions: &[Value],
    ) -> Result<(), &'static str> {
        self.validate()?;
        if (gross_won, deductions_won, net_won)
            != (self.gross_won, self.deductions_won, self.net_won)
        {
            return Err(TOTALS);
        }
        if let Some(expected) = self.deductions {
            // Compare only lines the calculator really produced. A residual
            // must never be reclassified as "other" to force agreement.
            let actual = itemize_lines(deductions, None).map_err(|_| SPLIT)?;
            if expected != actual {
                return Err(SPLIT);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::ExpectedRegister;
    use serde_json::{Value, json};

    fn controls() -> Value {
        json!({"expected_register":{
            "gross_won":50000, "deductions_won":1200, "net_won":48800,
            "deductions":{
                "national_pension_won":1000,"health_insurance_won":0,"long_term_care_won":0,
                "employment_insurance_won":0,"income_tax_won":200,"local_income_tax_won":20,
                "provisional_settlement_won":-40,"other_deductions_won":20
            }
        }})
    }

    #[test]
    fn refunds_and_other_items_reconcile_without_assuming_an_unexplained_residual() {
        let control = ExpectedRegister::from_source(Some(&controls()))
            .unwrap()
            .unwrap();
        let mut actual = vec![
            json!({"code":"INCOME_TAX","amount_won":200}),
            json!({"code":"NATIONAL_PENSION","amount_won":1000}),
            json!({"code":"LOCAL_INCOME_TAX","amount_won":20}),
            json!({"code":"PROVISIONAL_SETTLEMENT","amount_won":-40}),
        ];
        assert!(control.verify(50000, 1200, 48800, &actual).is_err());
        actual.push(json!({"code":"UNKNOWN","amount_won":20}));
        assert!(control.verify(50000, 1200, 48800, &actual).is_ok());
        actual[0]["amount_won"] = json!(199);
        actual[1]["amount_won"] = json!(1001);
        assert!(control.verify(50000, 1200, 48800, &actual).is_err());
    }

    #[test]
    fn the_split_is_complete_exact_and_cannot_be_removed() {
        let prior = controls();
        let mut changed = prior.clone();
        changed["expected_register"]["deductions"]["income_tax_won"] = json!(201);
        assert!(
            ExpectedRegister::from_source(Some(&changed))
                .unwrap()
                .unwrap()
                .validate()
                .is_err()
        );
        for bad in [json!(null), json!({}), json!({"income_tax_won":1})] {
            changed["expected_register"]["deductions"] = bad;
            assert!(ExpectedRegister::from_source(Some(&changed)).is_err());
        }
        changed["expected_register"]
            .as_object_mut()
            .unwrap()
            .remove("deductions");
        let flat = ExpectedRegister::from_source(Some(&changed))
            .unwrap()
            .unwrap();
        assert!(!ExpectedRegister::retained(&prior, Some(&flat)));
        assert!(ExpectedRegister::retained(&changed, Some(&flat)));
        assert!(flat.verify(50000, 1200, 48800, &[]).is_ok());
        let mut unsafe_amount = prior;
        let split = &mut unsafe_amount["expected_register"]["deductions"];
        split["employment_insurance_won"] = json!(9007199254740992_i64);
        split["health_insurance_won"] = json!(-9007199254740992_i64);
        assert!(
            ExpectedRegister::from_source(Some(&unsafe_amount))
                .unwrap()
                .unwrap()
                .validate()
                .is_err()
        );
    }
}

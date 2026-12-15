// SPDX-License-Identifier: LicenseRef-Proprietary
//! When the console needs a field. The import refuses or holds a row without a required
//! one; one needed before go-live is a payroll essential, as payroll's roster leaves out a
//! person with no assignment in the pay group's legal entity; nothing refuses without an
//! optional one. The field catalogue (`employee.json`) gives each field its tier, and the
//! import form shows it.

use serde::{Deserialize, Serialize};

use super::form::Text;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Required,
    BeforeGoLive,
    Optional,
}

/// Every tier, most needed first.
pub const TIERS: [Tier; 3] = [Tier::Required, Tier::BeforeGoLive, Tier::Optional];

/// A tier's name and what it means, as the form writes them.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TierWords {
    pub name: Text,
    pub note: Text,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SpecTiers {
    required: TierWords,
    before_go_live: TierWords,
    optional: TierWords,
}

impl SpecTiers {
    #[must_use]
    pub const fn get(&self, tier: Tier) -> &TierWords {
        match tier {
            Tier::Required => &self.required,
            Tier::BeforeGoLive => &self.before_go_live,
            Tier::Optional => &self.optional,
        }
    }
}

#[cfg(test)]
#[path = "tier_tests.rs"]
mod tests;

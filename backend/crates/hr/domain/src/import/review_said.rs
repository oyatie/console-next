// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the review queue says about a row that comes in: nothing to answer, never blocking.

use super::builder::Builder;
use crate::import::detect::known_target;
use crate::import::plan::{ImportRow, PlannedRow};

impl Builder<'_> {
    pub(super) fn said(&mut self, plan: &PlannedRow, row: &ImportRow) {
        // The file's own birth date is the one stored; one that is not is named with both dates.
        if row.birth_dates_differ()
            && matches!(plan.outcome, "insert" | "update" | "unchanged")
            && plan.deferred.iter().all(|kept| kept.field != "birth_date")
        {
            self.row(plan, "birth_date_mismatch", false, Some("birth_date"), None);
        }
        // The uploader's own phone is not theirs to change by an import.
        if crate::import::summary::phone_kept(plan) {
            self.row(plan, "phone_unstored", false, Some("phone"), None);
        }
        // A roster fact whose cell did not read stays empty on the person.
        if matches!(plan.outcome, "insert" | "update" | "unchanged") {
            for field in plan.facts_unread.iter().filter_map(|f| known_target(f)) {
                self.row(plan, "fact_invalid", false, Some(field), None);
            }
        }
    }
}

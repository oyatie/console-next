// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who reads what of somebody's exit.

use crate::Feature;

/// Who reads the reason somebody left for: whoever keeps the person's HR record, because the statutory
/// register states it, and whoever handles the exit. Everybody else reads the person, the last working
/// day and the stage.
pub const REASON_READERS: [Feature; 5] = [
    Feature::EmployeeDirectoryManage,
    Feature::ExitCaseReport,
    Feature::ExitCaseHrConfirm,
    Feature::ExitCaseHqConfirm,
    Feature::ExitSettlementManage,
];

/// Who also reads the words written about it: only whoever handles the exit.
pub const WORDS_READERS: [Feature; 4] = [
    Feature::ExitCaseReport,
    Feature::ExitCaseHrConfirm,
    Feature::ExitCaseHqConfirm,
    Feature::ExitSettlementManage,
];

/// Who reads the dismissal notice and the leave periods: whoever keeps the record or confirms the exit.
pub const NOTICE_READERS: [Feature; 2] =
    [Feature::EmployeeDirectoryManage, Feature::ExitCaseHrConfirm];

/// The lifecycle events that carry the reason and the words of an exit.
pub const EXIT_EVENTS: [&str; 3] = ["TERMINATE", "OFFBOARD", "EXIT_REVERSAL"];

/// What a reader reads of one person's exit beside the person, the last working day and the stage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ExitPart {
    pub reason: bool,
    pub words: bool,
    pub notice: bool,
}

impl ExitPart {
    /// Nobody reads the reason or the words of their own exit, whatever rights they hold.
    #[must_use]
    pub fn decide(own: bool, holds: impl Fn(Feature) -> bool) -> Self {
        let any = |features: &[Feature]| !own && features.iter().any(|feature| holds(*feature));
        Self {
            reason: any(&REASON_READERS),
            words: any(&WORDS_READERS),
            notice: any(&NOTICE_READERS),
        }
    }
}

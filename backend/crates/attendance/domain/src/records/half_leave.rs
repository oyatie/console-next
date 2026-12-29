// SPDX-License-Identifier: LicenseRef-Proprietary
use serde::{Deserialize, Serialize};

/// The half of a day's scheduled hours taken as approved leave.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HalfLeave {
    Am,
    Pm,
}

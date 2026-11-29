// SPDX-License-Identifier: LicenseRef-Proprietary
pub(super) const WORKORDER: &str = concat!(
    include_str!("../../../crates/workorder/rest/src/lib.rs"),
    "\n",
    include_str!("../../../crates/workorder/rest/src/equipment_console.rs")
);
pub(super) const FINANCIAL: &str = concat!(
    include_str!("../../../crates/financial/rest/src/lib.rs"),
    "\n",
    include_str!("../../../crates/financial/rest/src/equipment_console.rs")
);

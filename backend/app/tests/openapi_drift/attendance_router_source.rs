// SPDX-License-Identifier: LicenseRef-Proprietary
use super::RouteSource;

pub(super) const ATTENDANCE_ROUTER: RouteSource = RouteSource {
    name: "attendance REST router",
    surface: "attendance",
    source: concat!(
        include_str!("../../../crates/attendance/rest/src/lib.rs"),
        include_str!("../../../crates/attendance/rest/src/route_paths.rs"),
    ),
    ignored_route_refs: &[],
};

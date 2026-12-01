// SPDX-License-Identifier: LicenseRef-Proprietary
use super::RouteSource;

pub(super) const EXTENDED: RouteSource = RouteSource {
    name: "reporting REST router",
    surface: "reporting",
    source: include_str!("../../../crates/reporting/rest/src/routes.rs"),
    ignored_route_refs: &[],
};
pub(super) const BOARDS: RouteSource = RouteSource {
    name: "internal report board router",
    surface: "reporting-boards",
    source: include_str!("../../../crates/reporting/rest/src/boards.rs"),
    ignored_route_refs: &[],
};

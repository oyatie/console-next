// SPDX-License-Identifier: LicenseRef-Proprietary
use super::RouteSource;

pub(super) const SUPPORT_ROUTER: RouteSource = RouteSource {
    name: "support REST router",
    surface: "support",
    source: concat!(
        include_str!("../../../crates/support/rest/src/lib.rs"),
        "\n",
        include_str!("../../../crates/support/rest/src/desk.rs"),
        "\n",
        include_str!("../../../crates/support/rest/src/revisions.rs")
    ),
    ignored_route_refs: &[],
};

// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{CONFIGURED_ROUTE_SURFACES, normalize_path_parameters};
use std::collections::BTreeSet;

fn configured_surface_paths(surface_name: &str) -> Option<&'static [&'static str]> {
    CONFIGURED_ROUTE_SURFACES
        .iter()
        .find(|surface| surface.name == surface_name)
        .map(|surface| surface.paths)
}

pub(super) fn configured_source_inventory_paths(surface_name: &str) -> Option<BTreeSet<String>> {
    let mut inventory = BTreeSet::new();
    let split_surfaces = match surface_name {
        "workorder" => Some(["workorder", "workorder-mobile"]),
        "collaboration" => Some(["collaboration", "calendar"]),
        "sales" => Some(["sales", "sales-internal"]),
        _ => None,
    };
    if let Some(surfaces) = split_surfaces {
        for name in surfaces {
            let paths = configured_surface_paths(name)?;
            inventory.extend(paths.iter().map(|path| normalize_path_parameters(path)));
        }
        return Some(inventory);
    }

    let paths = configured_surface_paths(surface_name)?;
    inventory.extend(paths.iter().map(|path| normalize_path_parameters(path)));
    Some(inventory)
}

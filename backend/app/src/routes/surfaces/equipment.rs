// SPDX-License-Identifier: LicenseRef-Proprietary
#[cfg(any(
    feature = "equipment",
    feature = "equipment-console",
    feature = "financial",
    feature = "registry",
    feature = "workorder",
    feature = "workorder-dispatch"
))]
use super::{ConfiguredRouteSurface, surface};

#[cfg(all(feature = "equipment-console", not(feature = "registry")))]
pub(super) const REGISTRY: ConfiguredRouteSurface = surface(
    "equipment-registry",
    console_registry_rest::EQUIPMENT_CONSOLE_PATHS,
);
#[cfg(feature = "registry")]
pub(super) const REGISTRY: ConfiguredRouteSurface =
    surface("registry", console_registry_rest::REGISTRY_ROUTE_PATHS);

#[cfg(all(feature = "equipment-console", not(feature = "financial")))]
pub(super) const FINANCIAL: ConfiguredRouteSurface = surface(
    "equipment-financial",
    console_financial_rest::EQUIPMENT_CONSOLE_PATHS,
);
#[cfg(feature = "financial")]
pub(super) const FINANCIAL: ConfiguredRouteSurface =
    surface("financial", console_financial_rest::FINANCIAL_ROUTE_PATHS);

#[cfg(all(feature = "equipment-console", not(feature = "workorder")))]
pub(super) const WORKORDER: ConfiguredRouteSurface = surface(
    "equipment-workorder",
    console_workorder_rest::EQUIPMENT_CONSOLE_PATHS,
);
#[cfg(feature = "workorder")]
pub(super) const WORKORDER: ConfiguredRouteSurface =
    surface("workorder", console_workorder_rest::WORKORDER_ROUTE_PATHS);

#[cfg(feature = "equipment")]
pub(super) const RENTALS: ConfiguredRouteSurface = surface(
    "equipment-3r",
    console_equipment_rest::EQUIPMENT_3R_ROUTE_PATHS,
);

#[cfg(all(feature = "workorder-dispatch", not(feature = "dispatch")))]
pub(super) const DISPATCH: ConfiguredRouteSurface = surface(
    "workorder-dispatch",
    console_dispatch_rest::WORK_ORDER_DISPATCH_PATHS,
);
#[cfg(all(feature = "workorder", not(feature = "workspace")))]
pub(super) const WORKFLOW: ConfiguredRouteSurface = surface(
    "workorder-flow",
    &[crate::workflow_object_context::WORKFLOW_RUNS_FOR_OBJECT_PATH],
);

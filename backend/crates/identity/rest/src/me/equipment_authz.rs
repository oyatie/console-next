// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) fn served(
    principal: &Principal,
    registry: bool,
    rentals: bool,
) -> [(Feature, &'static str, bool); 4] {
    let reader = if feature_capability(principal, Feature::EquipmentRegisterRead)
        .is_some_and(|(level, _)| level == PermissionLevel::Allow)
    {
        Feature::EquipmentRegisterRead
    } else {
        Feature::WorkOrderReadAll
    };
    let import = console_platform_authz::equipment_import_feature(principal).ok();
    [
        (
            reader,
            "served_equipment",
            registry && console_platform_authz::equipment_read_scope(principal).is_ok(),
        ),
        (
            import.unwrap_or(Feature::EquipmentRegisterImport),
            "served_equipment_import",
            registry && import.is_some(),
        ),
        (
            Feature::Equipment3rObserve,
            "served_rentals",
            rentals
                && authorize_org_wide(principal, Action::new(Feature::Equipment3rObserve)).is_ok(),
        ),
        (Feature::Equipment3rObserve, "served_rental_record", rentals),
    ]
}

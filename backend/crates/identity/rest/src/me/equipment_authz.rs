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
            rentals && console_platform_authz::rental_observation_scope(principal).is_ok(),
        ),
        (Feature::Equipment3rObserve, "served_rental_record", rentals),
    ]
}

pub(super) fn project_work(principal: &Principal, enrolled: bool, response: &mut MeAuthzResponse) {
    if !enrolled {
        return;
    }
    for (name, features) in [
        (
            "served_work_orders",
            &[
                Feature::WorkOrderReadAll,
                Feature::WorkOrderStart,
                Feature::WorkReportSubmit,
            ][..],
        ),
        (
            "served_work_plans",
            &[
                Feature::DailyPlanRequest,
                Feature::DailyPlanReview,
                Feature::OrgWideQueueTriage,
            ][..],
        ),
    ] {
        if let Ok(branch_scope) = console_platform_authz::feature_branches(principal, features) {
            response.capabilities.push(MeAuthzCapability {
                feature: name.to_owned(),
                permission: "allow".to_owned(),
                org_wide: branch_scope.is_all(),
                scoped: false,
                branch_scope: branch_scope.into(),
                source: CapabilitySource::Grant,
            });
        }
    }
}

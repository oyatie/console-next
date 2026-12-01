// SPDX-License-Identifier: LicenseRef-Proprietary
//! Register grants apply to equipment rows only. Legacy equipment and work-order roles retain their scope.
use crate::{Feature, Principal};
use console_kernel_core::{BranchAudience, KernelError};

pub fn equipment_read_scope(principal: &Principal) -> Result<BranchAudience, KernelError> {
    visible_feature_scope(
        principal,
        &[Feature::EquipmentRegisterRead, Feature::WorkOrderReadAll],
    )
}
pub fn equipment_edit_scope(principal: &Principal) -> Result<BranchAudience, KernelError> {
    visible_feature_scope(
        principal,
        &[Feature::EquipmentRegisterEdit, Feature::EquipmentManage],
    )
}
pub fn rental_observation_scope(principal: &Principal) -> Result<BranchAudience, KernelError> {
    visible_feature_scope(principal, &[Feature::Equipment3rObserve])
}

pub fn equipment_import_feature(principal: &Principal) -> Result<Feature, KernelError> {
    for feature in [Feature::EquipmentRegisterImport, Feature::MasterListImport] {
        if crate::permit_organization(principal, feature).is_ok() {
            return Ok(feature);
        }
    }
    Err(KernelError::forbidden(
        "equipment import is outside the authorized organization scope",
    ))
}

pub fn visible_feature_scope(
    p: &Principal,
    features: &[Feature],
) -> Result<BranchAudience, KernelError> {
    crate::feature_branches(p, features)
}

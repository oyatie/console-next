// SPDX-License-Identifier: LicenseRef-Proprietary
//! Register grants apply to equipment rows only. Legacy equipment and work-order roles retain their scope.
use crate::{Action, Feature, Principal, authorize, authorize_capability};
use console_kernel_core::{BranchScope, KernelError};
use std::collections::BTreeSet;

pub fn equipment_read_scope(principal: &Principal) -> Result<BranchScope, KernelError> {
    visible_feature_scope(
        principal,
        &[Feature::EquipmentRegisterRead, Feature::WorkOrderReadAll],
    )
}
pub fn equipment_edit_scope(principal: &Principal) -> Result<BranchScope, KernelError> {
    visible_feature_scope(
        principal,
        &[Feature::EquipmentRegisterEdit, Feature::EquipmentManage],
    )
}
pub fn rental_observation_scope(principal: &Principal) -> Result<BranchScope, KernelError> {
    visible_feature_scope(principal, &[Feature::Equipment3rObserve])
}

pub fn equipment_import_feature(principal: &Principal) -> Result<Feature, KernelError> {
    for feature in [Feature::EquipmentRegisterImport, Feature::MasterListImport] {
        if crate::authorize_org_wide(principal, Action::new(feature)).is_ok() {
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
) -> Result<BranchScope, KernelError> {
    if features
        .iter()
        .any(|f| authorize_capability(p, Action::new(*f)).is_ok())
    {
        return Ok(p.branch_scope.clone());
    }
    let branches = match &p.branch_scope {
        BranchScope::Branches(visible) => visible.clone(),
        BranchScope::All => p
            .effective_feature_grants
            .iter()
            .filter(|g| features.contains(&g.feature))
            .filter_map(|g| match &g.branch_scope {
                BranchScope::Branches(held) => Some(held.iter().copied()),
                BranchScope::All => None,
            })
            .flatten()
            .collect(),
    };
    let visible: BTreeSet<_> = branches
        .into_iter()
        .filter(|b| {
            features
                .iter()
                .any(|f| authorize(p, Action::new(*f), *b).is_ok())
        })
        .collect();
    if visible.is_empty() {
        return Err(KernelError::forbidden(
            "equipment is outside the authorized branch scope",
        ));
    }
    Ok(BranchScope::Branches(visible))
}

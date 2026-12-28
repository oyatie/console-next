// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::{EffectiveFeatureGrant, PermissionLevel, Role};
use serde_json::json;
use std::collections::BTreeSet;

fn lifecycle_result() -> Value {
    json!({"items":[{"wrapper":{"employee_id":Uuid::new_v4(),"event_type":"GROUP_TRANSFER",
        "to_status":"ACTIVE","leave_type":"ILLNESS","cancel_reason":"private reason",
        "comment":"public note","group_transfer":{"consent_evidence_ref":"private-consent",
        "succession_evidence_ref":"private-succession","continuity":"CARRIED"}}}],
        "unrelated":{"leave_type":"unchanged","cancel_reason":"unchanged",
          "group_transfer":{"consent_evidence_ref":"unchanged"}}})
}

fn person_principal(role: Role) -> Principal {
    Principal::new(
        UserId::new(),
        OrgId::new(),
        BTreeSet::from([role]),
        BranchScope::All,
    )
}

#[test]
fn lost_manage_access_masks_lifecycle_results_recursively() {
    let reader = person_principal(Role::Executive);
    assert!(authorize_org_wide(&reader, Action::new(Feature::EmployeeDirectoryRead)).is_ok());
    let mut result = lifecycle_result();
    let unrelated = result["unrelated"].clone();
    mask_result(&reader, &mut result);
    let item = &result["items"][0]["wrapper"];
    assert!(item.get("leave_type").is_none());
    assert!(item.get("cancel_reason").is_none());
    assert!(item["group_transfer"].get("consent_evidence_ref").is_none());
    assert!(
        item["group_transfer"]
            .get("succession_evidence_ref")
            .is_none()
    );
    assert_eq!(item["comment"], "public note");
    assert_eq!(item["group_transfer"]["continuity"], "CARRIED");
    assert_eq!(result["unrelated"], unrelated);
}

#[test]
fn current_manager_keeps_lifecycle_details() {
    let mut result = lifecycle_result();
    let before = result.clone();
    mask_result(&person_principal(Role::SuperAdmin), &mut result);
    assert_eq!(result, before);
}

#[test]
fn scoped_manage_grant_does_not_unmask_org_wide_history() {
    let mut manager = person_principal(Role::Member);
    manager.effective_feature_grants = vec![EffectiveFeatureGrant::new(
        Feature::EmployeeDirectoryManage,
        PermissionLevel::Allow,
        BranchScope::Branches(BTreeSet::from([BranchId::new()])),
    )];
    let mut result = lifecycle_result();
    mask_result(&manager, &mut result);
    assert!(result["items"][0]["wrapper"].get("leave_type").is_none());
}

#[test]
fn saved_workplace_masking_uses_the_shared_personal_fields() {
    let id = Uuid::new_v4();
    let mut result = json!({"workplace":{
        "id":id,"legal_entity_id":Uuid::new_v4(),"default_branch_id":null,
        "current":{"name":"Public"},"can_manage":true
    },"unrelated":{"email":"Public"}});
    for field in WORKPLACE_PERSONAL_FIELDS {
        result["workplace"]["current"][field.name()] = json!("Private");
    }
    let original = result.clone();
    super::mask_entity_fields(
        &mut result,
        &std::collections::BTreeMap::from([(("workplace", id), true)]),
        None,
    );
    assert_eq!(result, original);
    super::mask_entity_fields(&mut result, &std::collections::BTreeMap::new(), None);
    for field in WORKPLACE_PERSONAL_FIELDS {
        assert_eq!(result["workplace"]["current"][field.name()], Value::Null);
    }
    assert_eq!(result["workplace"]["can_manage"], false);
    assert_eq!(result["workplace"]["current"]["name"], "Public");
    assert_eq!(result["unrelated"]["email"], "Public");
}

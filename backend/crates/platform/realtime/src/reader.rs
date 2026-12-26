// SPDX-License-Identifier: LicenseRef-Proprietary
//! A stream retains the authenticated tier; platform authority never becomes tenant grants.
use crate::filter::{ChangeRow, may_read};
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::{PlatformFeature, PlatformPrincipal, Principal};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChangeReader {
    Tenant(Box<Principal>, LiveDoors),
    Platform(PlatformPrincipal),
}

/// Doors decided on the account's live grants when the stream opened, as the REST reads behind them decide; a
/// built-in role on the session opens none of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LiveDoors {
    /// The bulk-job acts whose key the account holds over the whole tenant: those jobs' progress (`bulk_job`).
    pub bulk_job_acts: Vec<&'static str>,
}

impl From<Principal> for ChangeReader {
    fn from(value: Principal) -> Self {
        Self::Tenant(Box::new(value), LiveDoors::default())
    }
}
impl ChangeReader {
    pub(crate) fn user_id(&self) -> UserId {
        match self {
            Self::Tenant(p, _) => p.user_id,
            Self::Platform(p) => p.user_id,
        }
    }
    pub(crate) fn org_id(&self) -> OrgId {
        match self {
            Self::Tenant(p, _) => p.org_id,
            Self::Platform(_) => OrgId::platform(),
        }
    }
    pub(crate) fn branch_scope(&self) -> BranchScope {
        match self {
            Self::Tenant(p, _) => p.branch_scope.clone(),
            Self::Platform(_) => BranchScope::Branches(Default::default()),
        }
    }
    pub(crate) fn may_read(&self, row: &ChangeRow) -> bool {
        match self {
            Self::Tenant(p, live) => {
                if row.resource_type == "bulk_job" {
                    return row
                        .bulk_job_act
                        .as_deref()
                        .is_some_and(|act| live.bulk_job_acts.contains(&act));
                }
                matches!(
                    row.resource_type.as_str(),
                    "ops_recovery" | "support_session"
                ) || may_read(p, row)
            }
            Self::Platform(p) => match row.resource_type.as_str() {
                "ops_recovery" => p.authorize(PlatformFeature::TenantCreate).is_ok(),
                "tenant_erase" => p.authorize(PlatformFeature::TenantRemove).is_ok(),
                "platform_operator" => p.has_feature(PlatformFeature::OperatorManage),
                _ => false,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bulk job's progress reaches a stream opened on live tenant-wide grants, and never one whose built-in role
    /// alone would pass the matrix: the job's REST read refuses that account too.
    #[test]
    fn a_bulk_job_reaches_only_a_reader_with_the_live_grant() {
        let role_only = Principal::new(
            UserId::new(),
            OrgId::one(),
            [console_platform_authz::Role::SuperAdmin].into(),
            BranchScope::All,
        );
        let job = |act: &str| ChangeRow {
            seq: 1,
            resource_type: "bulk_job".into(),
            resource_id: Some(uuid::Uuid::new_v4().to_string()),
            branch_id: None,
            ver: None,
            bulk_job_act: Some(act.into()),
        };
        let row = job("setup_delete");
        assert!(!ChangeReader::from(role_only.clone()).may_read(&row));
        let live = LiveDoors {
            bulk_job_acts: vec!["setup_delete"],
        };
        let reader = ChangeReader::Tenant(Box::new(role_only), live);
        assert!(reader.may_read(&row));
        // Each job reaches the holders of its own act's key: a directory manager never hears of an exit job.
        assert!(!reader.may_read(&job("exit_report")));
        assert!(!reader.may_read(&ChangeRow {
            bulk_job_act: None,
            ..row
        }));
    }
    #[test]
    fn tenant_without_roles_receives_recovery_hints_only() {
        let reader = ChangeReader::from(Principal::new(
            UserId::new(),
            OrgId::one(),
            Default::default(),
            BranchScope::All,
        ));
        for (kind, allowed) in [
            ("ops_recovery", true),
            ("tenant_erase", false),
            ("employee", false),
        ] {
            let row = ChangeRow {
                seq: 1,
                resource_type: kind.into(),
                resource_id: None,
                branch_id: None,
                ver: None,
                bulk_job_act: None,
            };
            assert_eq!(reader.may_read(&row), allowed, "{kind}");
        }
    }

    #[test]
    fn appearance_hints_are_tenant_wide_or_restricted_to_the_workspace_owner() {
        let user = UserId::new();
        let reader = ChangeReader::from(Principal::new(
            user,
            OrgId::one(),
            Default::default(),
            BranchScope::All,
        ));
        for (kind, id, allowed) in [
            ("workspace", Some(user.to_string()), true),
            ("workspace", Some(UserId::new().to_string()), false),
            ("workspace", None, false),
            // A bulk job's submitter follows it on their own key, whatever grant they hold.
            ("bulk_job_own", Some(user.to_string()), true),
            ("bulk_job_own", Some(UserId::new().to_string()), false),
            ("bulk_job_own", None, false),
            // Leave reaches each account that may read the request, never by the request itself.
            ("leave", Some(user.to_string()), true),
            ("leave", Some(UserId::new().to_string()), false),
            ("leave_request", Some(user.to_string()), false),
            ("console_rollout", None, true),
            ("tenant_settings", None, true),
            ("console_rollout", Some(user.to_string()), false),
            ("tenant_settings", Some(user.to_string()), false),
        ] {
            let row = ChangeRow {
                seq: 1,
                resource_type: kind.into(),
                resource_id: id,
                branch_id: None,
                ver: None,
                bulk_job_act: None,
            };
            assert_eq!(reader.may_read(&row), allowed);
        }
    }
    #[test]
    fn platform_stream_has_only_authorized_operator_hints() {
        let reader = ChangeReader::Platform(PlatformPrincipal::new(UserId::new()));
        for (kind, allowed) in [
            ("ops_recovery", true),
            ("tenant_erase", true),
            ("platform_operator", true),
            ("employee", false),
            ("tenant", false),
            ("unknown", false),
        ] {
            let row = ChangeRow {
                seq: 1,
                resource_type: kind.into(),
                resource_id: None,
                branch_id: None,
                ver: None,
                bulk_job_act: None,
            };
            assert_eq!(reader.may_read(&row), allowed);
        }
    }

    #[test]
    fn erasure_hints_require_tenant_remove_and_never_grant_tenant_content() {
        for (features, expected) in [
            (vec![PlatformFeature::TenantCreate], false),
            (vec![PlatformFeature::TenantRemove], true),
            (vec![], false),
        ] {
            let principal: PlatformPrincipal = serde_json::from_value(serde_json::json!({
                "user_id": UserId::new(), "features": features,
            }))
            .unwrap();
            let reader = ChangeReader::Platform(principal);
            for kind in ["tenant_erase", "employee", "tenant", "unknown"] {
                let row = ChangeRow {
                    seq: 1,
                    resource_type: kind.into(),
                    resource_id: None,
                    branch_id: None,
                    ver: None,
                    bulk_job_act: None,
                };
                assert_eq!(reader.may_read(&row), kind == "tenant_erase" && expected);
            }
        }
    }
}

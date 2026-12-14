// SPDX-License-Identifier: LicenseRef-Proprietary
//! Tenant grants own leave admission; live built-in roles remain compatible during transition.
use super::{ActionBundle, Fact};
use std::sync::OnceLock;

const ACTION: &str = "leave_manage";
const SCHEMA: &str = r#"entity Subject = { "org": String, "roles": Set<String> };
entity Resource = { "org": String };
action leave_manage appliesTo { principal: [Subject], resource: [Resource],
 context: { "approves_leave": Bool, "manages_directory": Bool, "branch_member": Bool } };"#;
const POLICIES: &str = r#"permit(principal, action == Action::"leave_manage", resource)
when { principal.org == resource.org && (context.approves_leave ||
 context.manages_directory ||
 principal.roles.contains("SUPER_ADMIN") ||
 (principal.roles.contains("ADMIN") && context.branch_member)) };"#;

/// Admit non-decision leave administration (home-branch routing, charge resolution).
/// Deliberately excludes `approves_leave` so a leave-approval-only grant cannot alter
/// employee directory routing or HR settings.
pub fn decide(
    actor: &str,
    org: &str,
    roles: &[&str],
    manages: bool,
    member: bool,
) -> Result<bool, String> {
    decide_with_approval(actor, org, roles, false, manages, member)
}

/// Admit a leave approval / timing-change consultation decision.
/// Allows dedicated `leave::approve` (`Feature::LeaveApprove`) grants without
/// `EmployeeDirectoryManage`, while preserving backwards compatibility for existing
/// HR/admin grants that held `EmployeeDirectoryManage` or built-in admin roles.
pub fn decide_with_approval(
    actor: &str,
    org: &str,
    roles: &[&str],
    approves_leave: bool,
    manages_directory: bool,
    member: bool,
) -> Result<bool, String> {
    static BUNDLE: OnceLock<Result<ActionBundle, String>> = OnceLock::new();
    BUNDLE
        .get_or_init(|| ActionBundle::compile(ACTION, SCHEMA, POLICIES))
        .as_ref()
        .map_err(Clone::clone)?
        .decide(
            actor,
            org,
            roles,
            org,
            &[
                ("approves_leave", Fact::Bool(approves_leave)),
                ("manages_directory", Fact::Bool(manages_directory)),
                ("branch_member", Fact::Bool(member)),
            ],
        )
}

#[cfg(test)]
mod tests {
    use super::{decide, decide_with_approval};

    #[test]
    fn leave_approve_grant_decides_leave_without_employee_directory_manage() {
        assert_eq!(
            decide_with_approval("u-approver", "org-1", &["MEMBER"], true, false, false),
            Ok(true),
            "dedicated leave:approve grant must decide leave without EmployeeDirectoryManage"
        );
        assert_eq!(
            decide("u-approver", "org-1", &["MEMBER"], false, false),
            Ok(false),
            "leave:approve alone must not pass directory-management leave gates"
        );
    }

    #[test]
    fn employee_directory_manage_and_builtin_admins_keep_backwards_compatibility() {
        assert_eq!(
            decide_with_approval("u-hr", "org-1", &["MEMBER"], false, true, false),
            Ok(true),
            "existing EmployeeDirectoryManage holders keep leave decision compatibility"
        );
        assert_eq!(decide("u-hr", "org-1", &["MEMBER"], true, false), Ok(true));
        assert_eq!(
            decide_with_approval("u-sa", "org-1", &["SUPER_ADMIN"], false, false, false),
            Ok(true)
        );
        assert_eq!(
            decide_with_approval("u-admin", "org-1", &["ADMIN"], false, false, true),
            Ok(true)
        );
        assert_eq!(
            decide_with_approval("u-admin-other", "org-1", &["ADMIN"], false, false, false),
            Ok(false),
            "out-of-branch ADMIN without grants must remain denied"
        );
        assert_eq!(
            decide_with_approval("u-member", "org-1", &["MEMBER"], false, false, true),
            Ok(false),
            "plain MEMBER without leave:approve or directory manage must remain denied"
        );
    }
}

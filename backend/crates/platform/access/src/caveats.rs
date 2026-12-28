//! What a grant line does NOT reach over a scope narrower than the tenant
//! (AX-5), as stable codes the screens word: every HR door decides per person
//! over the grant set, and these doors stay whole-tenant (a holder gets the
//! typed `scope_tenant_wide_only`). A tenant-wide grant has no such caveat; a
//! stored line no door asks for at its scope says so at every scope.

use console_platform_authz::access::{Domain, Level, NodeKind, enforced, enforced_at};

/// The caveat codes of one (domain, level) line over a `kind` scope.
#[must_use]
pub fn caveats(domain: Domain, level: Level, kind: NodeKind) -> Vec<&'static str> {
    if !enforced_at(domain, level).contains(&kind) {
        // View comes with every other level; beside one that works it needs no word of its own.
        let implied = level == Level::View && enforced(domain).any(|(_, at)| at.contains(&kind));
        return if implied {
            Vec::new()
        } else {
            vec!["no_effect_at_scope"]
        };
    }
    if kind == NodeKind::Tenant {
        return Vec::new();
    }
    match (domain, level) {
        // Register, HR record cards and history: only people inside this scope.
        (Domain::HrBasic, Level::View) => vec!["scope_people"],
        // Registration only into this scope; register import, employee number rules and
        // bulk changes, bulk correction, same-person merge and change bundles: tenant-wide
        // access only.
        (Domain::HrBasic, Level::Edit) => vec!["scope_register", "tenant_wide_hr_basic"],
        (Domain::HrBasic, Level::Export) => vec!["scope_export"],
        // Issuing appointments to several people at once: tenant-wide access only.
        (Domain::Appointment, Level::Edit) => vec!["scope_people", "tenant_wide_bulk_appointment"],
        // Exit report and HR confirmation: people in scope; settlement and closing are
        // still by branch.
        (Domain::Exit, Level::Edit) => vec!["scope_people", "exit_settlement_branch"],
        // A department grant corrects its people's hours; giving them a schedule asks for their
        // workplace or legal entity.
        (Domain::Attendance, Level::Edit) if kind == NodeKind::Department => {
            vec!["workplace_records"]
        }
        // A login is managed by the branches of a place, and a department has none.
        (Domain::Access, Level::Edit) if kind == NodeKind::Department => {
            vec!["tenant_wide_roles", "accounts_from_workplace"]
        }
        (Domain::Access, Level::View | Level::Edit) => vec!["tenant_wide_roles"],
        (Domain::Audit, Level::View) => vec!["tenant_wide_access_log"],
        (Domain::Settings, Level::Edit) => vec!["tenant_wide_reason_codes"],
        (Domain::Exceptions, Level::Edit) => vec!["tenant_wide_period_locks"],
        (Domain::Bank, Level::Export) => vec!["tenant_wide_transfer_file"],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tenant_grant_has_no_caveat_and_a_scoped_hr_edit_names_the_tenant_wide_doors() {
        assert!(caveats(Domain::HrBasic, Level::Edit, NodeKind::Tenant).is_empty());
        assert_eq!(
            caveats(Domain::HrBasic, Level::Edit, NodeKind::LegalEntity),
            ["scope_register", "tenant_wide_hr_basic"]
        );
        assert_eq!(
            caveats(Domain::Appointment, Level::Edit, NodeKind::Department),
            ["scope_people", "tenant_wide_bulk_appointment"]
        );
        assert_eq!(
            caveats(Domain::Attendance, Level::Edit, NodeKind::Department),
            ["workplace_records"]
        );
        assert!(caveats(Domain::Attendance, Level::Edit, NodeKind::Workplace).is_empty());
        assert!(caveats(Domain::Attendance, Level::Approve, NodeKind::Department).is_empty());
        assert_eq!(
            caveats(Domain::Access, Level::Edit, NodeKind::Workplace),
            ["tenant_wide_roles"]
        );
    }

    #[test]
    fn a_stored_line_without_effect_says_so_and_an_implied_view_stays_quiet() {
        for (domain, level, kind) in [
            (Domain::Org, Level::Edit, NodeKind::Department),
            (Domain::Documents, Level::Approve, NodeKind::Tenant),
            (Domain::Documents, Level::View, NodeKind::Tenant),
        ] {
            assert_eq!(caveats(domain, level, kind), ["no_effect_at_scope"]);
        }
        assert!(caveats(Domain::Appointment, Level::View, NodeKind::Tenant).is_empty());
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! Withdrawing a submitted document belongs to its drafter, even after a grant ends, and to
//! whoever administers org changes over it.
use super::{ActionBundle, Fact};
use console_kernel_core::KernelError;
use std::sync::OnceLock;

const ACTION: &str = "org_change_cancel";
const SCHEMA: &str = r#"entity Subject = { "org": String, "roles": Set<String> };
entity Resource = { "org": String };
action org_change_cancel appliesTo { principal: [Subject], resource: [Resource],
  context: { "holds_permission": Bool, "actor_is_drafter": Bool, "in_approval": Bool, "administers": Bool }
};"#;
const POLICIES: &str = r#"permit(principal, action == Action::"org_change_cancel", resource)
when { principal.org == resource.org &&
  (if context.in_approval then context.actor_is_drafter || context.administers
   else context.holds_permission) };
@reason("org_change.refuse.withdraw_not_allowed")
forbid(principal, action == Action::"org_change_cancel", resource)
when { context.in_approval && !context.actor_is_drafter && !context.administers };
"#;

#[derive(Debug, Clone, Copy)]
pub struct Facts {
    pub holds_permission: bool,
    pub actor_is_drafter: bool,
    pub in_approval: bool,
    /// Holds the grant that administers org changes over the target.
    pub administers: bool,
}

pub fn enforce(
    actor: &str,
    org: &str,
    resource_org: &str,
    facts: Facts,
) -> Result<(), KernelError> {
    static BUNDLE: OnceLock<Result<ActionBundle, String>> = OnceLock::new();
    let decision = BUNDLE
        .get_or_init(|| ActionBundle::compile(ACTION, SCHEMA, POLICIES))
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|bundle| {
            bundle.decide_with_reasons(
                actor,
                org,
                &[],
                resource_org,
                &[
                    ("holds_permission", Fact::Bool(facts.holds_permission)),
                    ("actor_is_drafter", Fact::Bool(facts.actor_is_drafter)),
                    ("in_approval", Fact::Bool(facts.in_approval)),
                    ("administers", Fact::Bool(facts.administers)),
                ],
            )
        });
    match decision {
        Ok((true, _)) => Ok(()),
        Ok((false, reasons))
            if facts.holds_permission
                && reasons.iter().any(|r| r == "org_change.refuse.withdraw_not_allowed") =>
        {
            Err(KernelError::forbidden(
                "only the drafter, or whoever administers org changes over it, can withdraw a submitted change",
            )
            .with_code("org_change.refuse.withdraw_not_allowed"))
        }
        Ok((false, _)) if org == resource_org && facts.actor_is_drafter => Err(
            KernelError::forbidden("org-change draft permission required")
                .with_code("org_change.refuse.missing_grant"),
        ),
        _ => Err(KernelError::not_found("org-change request was not found")
            .with_code("org_change.refuse.missing_grant")),
    }
}

#[cfg(test)]
#[path = "org_change_cancel_tests.rs"]
mod tests;

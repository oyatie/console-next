// SPDX-License-Identifier: LicenseRef-Proprietary
//! Consulting rows have no branch. The grant node is the target: only a
//! same-tenant Tenant node from the matching governed permission can grant.
use super::{Feature, KernelError, Principal};
use crate::cedar_pbac::actions::{ActionBundle, Fact};
use std::sync::OnceLock;

const ACTION: &str = "consulting_tenant_grant";
const SCHEMA: &str = r#"entity Subject = { "org": String, "roles": Set<String> };
entity Resource = { "org": String };
action consulting_tenant_grant appliesTo { principal: [Subject], resource: [Resource],
context: { "requested": String, "granted": String, "kind": String, "support": Bool } };"#;
const POLICY: &str = r#"permit(principal, action == Action::"consulting_tenant_grant", resource)
when { principal.org == resource.org && !context.support && context.kind == "TENANT" &&
       ["consulting_read", "consulting_manage"].contains(context.requested) &&
       context.requested == context.granted };"#;

pub(super) fn governed(principal: &Principal, requested: Feature) -> Result<bool, KernelError> {
    static BUNDLE: OnceLock<Result<ActionBundle, String>> = OnceLock::new();
    let bundle = BUNDLE
        .get_or_init(|| ActionBundle::compile(ACTION, SCHEMA, POLICY))
        .as_ref()
        .map_err(|_| KernelError::forbidden("consulting policy unavailable"))?;
    for grant in principal.scopes_for(requested) {
        let allowed = bundle
            .decide(
                &principal.user_id.to_string(),
                &principal.org_id.to_string(),
                &[],
                &grant.id.to_string(),
                &[
                    ("requested", Fact::Str(requested.as_str().into())),
                    ("granted", Fact::Str(grant.feature.as_str().into())),
                    ("kind", Fact::Str(grant.kind.as_str().into())),
                    ("support", Fact::Bool(principal.support.is_some())),
                ],
            )
            .map_err(|_| KernelError::forbidden("consulting policy evaluation failed"))?;
        if allowed {
            return Ok(true);
        }
    }
    Ok(false)
}

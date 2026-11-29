// SPDX-License-Identifier: LicenseRef-Proprietary
//! The role entries come from the same feature catalog as legacy accounts.
//! Cedar decides role/permission, target geometry, and whether an all-tenant
//! action is permitted. The row residual is the union of permitted intersections.
use std::{collections::BTreeMap, sync::OnceLock};

use crate::cedar_pbac::actions::{ActionBundle, Fact};
use crate::{Action, Feature, PermissionLevel, Principal, Role};
use console_kernel_core::{BranchAudience, BranchId, KernelError};

const SCHEMA: &str = r#"entity Subject = { "org": String, "roles": Set<String> };
entity Resource = { "org": String };
action FEATURE appliesTo {principal: [Subject], resource: [Resource], context: {
    "source": String, "permission": String, "required": String, "target": String,
    "membership_all": Bool, "membership_empty": Bool, "member_of_target": Bool,
    "grant_all": Bool, "grant_on_target": Bool, "covers_membership": Bool, "overlap": Bool
}};"#;

fn roles(feature: Feature, required: PermissionLevel, organization: bool) -> String {
    let allowed = Role::ALL
        .iter()
        .filter(|role| {
            (!organization || matches!(role, Role::SuperAdmin | Role::Executive))
                && crate::permission_for(**role, feature).satisfies(required)
        })
        .map(|role| format!(r#""{}""#, role.as_str()))
        .collect::<Vec<_>>();
    if allowed.is_empty() {
        "false".into()
    } else {
        format!("principal.roles.containsAny([{}])", allowed.join(","))
    }
}

fn role_policy(feature: Feature, organization: bool) -> String {
    [
        PermissionLevel::Allow,
        PermissionLevel::Limited,
        PermissionLevel::RequestOnly,
    ]
    .into_iter()
    .map(|permission| {
        format!(
            r#"(context.required == "{}" && {})"#,
            permission.as_str(),
            roles(feature, permission, organization)
        )
    })
    .collect::<Vec<_>>()
    .join(" || ")
}

fn compile(feature: Feature) -> Result<ActionBundle, String> {
    let name = feature.as_str();
    let policies = format!(
        r#"
permit(principal, action == Action::"{name}", resource) when {{
    principal.org == resource.org &&
    ((context.source == "grant" &&
        (context.permission == "allow" || context.permission == context.required)) ||
     (context.source == "roles" &&
        (if context.target == "organization" then ({org_roles}) else ({row_roles})))) &&
    ((context.target == "branch" && context.member_of_target && context.grant_on_target) ||
     (context.target == "rows" && context.overlap) ||
     (context.target == "capability" && !context.membership_empty && context.covers_membership) ||
     (context.target == "organization" && context.membership_all && context.grant_all))
}};"#,
        org_roles = role_policy(feature, true),
        row_roles = role_policy(feature, false)
    );
    ActionBundle::compile(name, &SCHEMA.replace("FEATURE", name), &policies)
}

fn bundle(feature: Feature) -> Result<&'static ActionBundle, KernelError> {
    type Cache = BTreeMap<Feature, OnceLock<Result<ActionBundle, String>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let bundles =
        CACHE.get_or_init(|| Feature::ALL.iter().map(|f| (*f, OnceLock::new())).collect());
    let Some(entry) = bundles.get(&feature) else {
        return Err(KernelError::forbidden("unknown operational feature"));
    };
    entry.get_or_init(|| compile(feature)).as_ref().map_err(|e| {
        tracing::error!(error=%e, feature=feature.as_str(), "operational Cedar policy unavailable");
        KernelError::forbidden("operational policy unavailable")
    })
}

#[derive(Clone, Copy)]
pub(super) enum Target {
    Branch(BranchId),
    Rows,
    Capability,
    Organization,
}

pub(super) struct Decision<'a> {
    pub(super) membership: BranchAudience,
    pub(super) principal: &'a Principal,
}

impl Decision<'_> {
    pub(super) fn allows(
        &self,
        action: Action,
        target: Target,
        grant: Option<(&BranchAudience, PermissionLevel)>,
    ) -> Result<bool, KernelError> {
        let all = BranchAudience::all();
        let (source, coverage, permission) = match grant {
            Some((scope, permission)) => ("grant", scope, permission.as_str()),
            None => ("roles", &all, ""),
        };
        let (kind, branch) = match target {
            Target::Branch(branch) => ("branch", Some(branch)),
            Target::Rows => ("rows", None),
            Target::Capability => ("capability", None),
            Target::Organization => ("organization", None),
        };
        let org = self.principal.org_id.to_string();
        bundle(action.feature())?.decide(
            &self.principal.user_id.to_string(), &org,
            &self.principal.roles.iter().map(|role| role.as_str()).collect::<Vec<_>>(), &org,
            &[
                ("source", Fact::Str(source.into())), ("permission", Fact::Str(permission.into())),
                ("required", Fact::Str(action.required_permission().as_str().into())), ("target", Fact::Str(kind.into())),
                ("membership_all", Fact::Bool(self.membership.is_all())), ("membership_empty", Fact::Bool(self.membership.is_empty())),
                ("member_of_target", Fact::Bool(branch.is_some_and(|b| self.membership.allows(b)))),
                ("grant_all", Fact::Bool(coverage.is_all())), ("grant_on_target", Fact::Bool(branch.is_some_and(|b| coverage.allows(b)))),
                ("covers_membership", Fact::Bool(coverage.covers(&self.membership))), ("overlap", Fact::Bool(coverage.overlaps(&self.membership))),
            ],
        ).map_err(|e| {
            tracing::error!(error=%e, feature=action.feature().as_str(), "operational Cedar decision failed");
            KernelError::forbidden("operational policy evaluation failed")
        })
    }
}

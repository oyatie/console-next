use super::served_modules::ServedModules;
#[path = "equipment_authz.rs"]
mod equipment;
use console_kernel_core::BranchScope;
use console_platform_authz::{
    Action, Feature, PermissionLevel, Principal, authorize_org_wide, permission_for,
};
use serde::Serialize;
use uuid::Uuid;

// ---------------------------------------------------------------------------
// Authorization projection: GET /api/v1/me/authz (charter G-a)
// ---------------------------------------------------------------------------

/// The caller's authorization projection. NON-AUTHORITATIVE: `authority` is
/// always `advisory_ui_only` (mirroring `web/src/auth/policyProjection.ts`) —
/// the backend matrix (`authorize`) remains the sole enforcer; this only lets
/// the console render by grant instead of by hardcoded role lists (the class of
/// drift behind the ADMIN /overview 403 bug). `source = legacy_matrix` today;
/// the Cedar enforce-flip later flips it to `cedar` with this shape unchanged.
#[derive(Debug, Serialize)]
pub(crate) struct MeAuthzResponse {
    pub(crate) authority: &'static str,
    pub(crate) source: &'static str,
    pub(crate) user_id: Uuid,
    pub(crate) org_id: Uuid,
    /// Roles as principal attributes (canonical role keys).
    pub(crate) roles: Vec<String>,
    pub(crate) branch_scope: BranchScope,
    /// What the caller may use — deny-by-omission: a feature the caller cannot
    /// use at all is OMITTED. Each entry says whether a held grant or a record
    /// naming the caller puts it there (`source`).
    pub(crate) capabilities: Vec<MeAuthzCapability>,
}

/// Why a capability is offered. No default: every entry built by hand must
/// name a source, and the tests check that name against an account holding
/// nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CapabilitySource {
    /// A role or access grant the caller holds.
    Grant,
    /// A record names the caller (an evaluation enrollment); the entry rests on
    /// no grant, even when the caller holds others.
    Enrollment,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct MeAuthzCapability {
    /// `Feature::as_str` snake_case key (matches `/api/v1/policy/features`).
    pub(crate) feature: String,
    /// `deny` is never emitted (omitted instead); one of `request_only`,
    /// `limited`, `allow`.
    pub(crate) permission: String,
    /// The branch subset this `permission` level actually holds over — NOT
    /// necessarily the caller's full `branch_scope`. A branch-narrowed custom
    /// grant (`EffectiveFeatureGrant::branch_scope`, already intersected with
    /// the caller's live scope by `resolve_effective_feature_grants_in_org`)
    /// only elevates the capability within its own branches; collapsing to a
    /// single scalar permission without this would over-promise the grant to
    /// every branch the caller can act in, an affordance the real `authorize`
    /// call would then 403 outside this scope — the exact class of drift this
    /// endpoint exists to fix. The UI must intersect this with its target
    /// branch before offering the affordance.
    pub(crate) branch_scope: BranchScope,
    /// Whether the caller passes the ORG-WIDE gate for this feature
    /// (`authorize_org_wide` at `allow`): all-branch scope, held by
    /// SUPER_ADMIN/EXECUTIVE or an org-wide custom grant. Org-wide screens with
    /// no branch in the request (e.g. period locks) must gate on this, not on
    /// `branch_scope`, which only says where per-branch actions hold.
    pub(crate) org_wide: bool,
    /// AX-5: held over part of the tenant through access grants, so the
    /// per-resource doors admit the caller inside that scope. Whole-tenant
    /// doors refuse it (`scope_tenant_wide_only`): gate those on `org_wide`.
    pub(crate) scoped: bool,
    pub(crate) source: CapabilitySource,
}

pub(crate) fn permission_rank(level: PermissionLevel) -> u8 {
    match level {
        PermissionLevel::Deny => 0,
        PermissionLevel::RequestOnly => 1,
        PermissionLevel::Limited => 2,
        PermissionLevel::Allow => 3,
    }
}

pub(crate) fn branch_scope_union(a: &BranchScope, b: &BranchScope) -> BranchScope {
    match (a, b) {
        (BranchScope::All, _) | (_, BranchScope::All) => BranchScope::All,
        (BranchScope::Branches(x), BranchScope::Branches(y)) => {
            BranchScope::Branches(x.union(y).copied().collect())
        }
    }
}

/// The caller's effective permission for one feature, paired with the branch
/// subset it holds over — exactly the `OR` the enforcer (`authorize`)
/// evaluates, projected to a single (level, scope) pair. Built-in roles hold
/// uniformly across the caller's full `branch_scope` (`authorize` never
/// branch-narrows a role permission beyond the principal's own scope). A
/// custom grant only elevates the capability within `grant.branch_scope`
/// (already the live-scope-intersected effective set) — a lower-ranked grant
/// never widens the current best scope, and an equal-ranked grant unions in
/// (there can be more than one branch-narrowed grant for the same feature).
pub(crate) fn feature_capability(
    principal: &Principal,
    feature: Feature,
) -> Option<(PermissionLevel, BranchScope)> {
    let role_level = principal
        .roles
        .iter()
        .map(|role| permission_for(*role, feature))
        .max_by_key(|level| permission_rank(*level))
        .unwrap_or(PermissionLevel::Deny);
    let mut best = role_level;
    let mut best_scope = principal.branch_scope.clone();

    for grant in principal
        .effective_feature_grants
        .iter()
        .filter(|grant| grant.feature == feature)
    {
        match permission_rank(grant.permission).cmp(&permission_rank(best)) {
            std::cmp::Ordering::Greater => {
                best = grant.permission;
                best_scope = grant.branch_scope.clone();
            }
            std::cmp::Ordering::Equal => {
                best_scope = branch_scope_union(&best_scope, &grant.branch_scope);
            }
            std::cmp::Ordering::Less => {}
        }
    }

    (best != PermissionLevel::Deny).then_some((best, best_scope))
}

pub(crate) fn me_authz_projection(principal: &Principal) -> MeAuthzResponse {
    let capabilities = Feature::ALL
        .into_iter()
        .filter_map(|feature| {
            let (level, scope) = feature_capability(principal, feature)?;
            let org_wide = authorize_org_wide(principal, Action::new(feature)).is_ok();
            Some(MeAuthzCapability {
                feature: feature.as_str().to_owned(),
                permission: level.as_str().to_owned(),
                branch_scope: scope,
                scoped: !org_wide && principal.scopes_for(feature).next().is_some(),
                org_wide,
                source: CapabilitySource::Grant,
            })
        })
        .collect();
    MeAuthzResponse {
        authority: "advisory_ui_only",
        source: "legacy_matrix",
        user_id: *principal.user_id.as_uuid(),
        org_id: *principal.org_id.as_uuid(),
        roles: principal
            .roles
            .iter()
            .map(|role| role.as_str().to_owned())
            .collect(),
        branch_scope: principal.branch_scope.clone(),
        capabilities,
    }
}

/// Project the enrollment and permission decisions supplied by each owning module.
pub(crate) fn served_authz_projection(
    principal: &Principal,
    modules: ServedModules,
) -> MeAuthzResponse {
    let ServedModules {
        work_orders,
        equipment: (registry, rentals),
        mail,
        notification_center,
        documents,
        sales,
        analytics_projection,
        integrity: (read_findings, triage_findings),
        ledger,
        compliance: (read_compliance, manage_compliance),
        consulting: (read_consulting, manage_consulting),
        evidence: (read_evidence, propose_evidence, accept_evidence),
        benefits: (read_benefits, manage_benefits),
        support: (intake, desk, comment),
        notices: (read_notices, manage_notices),
        reporting: (kpi, diary),
        inspections: (schedules, rounds),
        calendar,
        polls,
        evaluation_tasks,
        evaluation_cycles: (read_cycles, manage_cycles),
    } = modules;
    let mut response = me_authz_projection(principal);
    equipment::project_work(principal, work_orders, &mut response);
    if documents
        && let Some(cap) = response
            .capabilities
            .iter()
            .find(|cap| cap.feature == Feature::EvidenceAttach.as_str())
            .cloned()
    {
        response.capabilities.push(MeAuthzCapability {
            feature: "documents".to_owned(),
            ..cap
        });
    }
    for (feature, name, allowed) in [
        (Feature::KpiRead, "served_reporting_kpi", kpi),
        (Feature::DailyPlanReview, "served_work_diary", diary),
        (
            if read_consulting {
                Feature::ConsultingRead
            } else {
                Feature::ConsultingManage
            },
            "served_consulting_entry",
            read_consulting || manage_consulting,
        ),
        (
            Feature::ConsultingRead,
            "served_consulting",
            read_consulting,
        ),
        (
            Feature::ConsultingManage,
            "served_consulting_manage",
            manage_consulting,
        ),
        (
            Feature::KpiRead,
            "analytics_projection",
            analytics_projection,
        ),
        (Feature::MailAccountManage, "served_mail_settings", mail),
        (Feature::Login, "served_calendar", calendar),
        (
            Feature::Login,
            "served_notification_center",
            notification_center,
        ),
        (Feature::Login, "served_polls", polls),
        (Feature::Login, "served_support_intake", intake),
        (Feature::AssigneeManage, "served_support_desk", desk),
        (Feature::WorkOrderStart, "served_support_comment", comment),
        (Feature::Login, "served_notices", read_notices),
        (
            Feature::NoticeManage,
            "served_notice_manage",
            manage_notices,
        ),
        (Feature::SalesManage, "served_sales_manage", sales),
        (
            Feature::InspectionScheduleManage,
            "served_inspection_schedules",
            schedules,
        ),
        (
            Feature::InspectionRoundComplete,
            "served_inspection_rounds",
            rounds,
        ),
        (
            Feature::ComplianceDomainRead,
            "served_compliance_evidence",
            read_evidence,
        ),
        (
            Feature::ComplianceEvidenceLink,
            "served_compliance_evidence_link",
            propose_evidence,
        ),
        (
            Feature::ComplianceDomainManage,
            "served_compliance_evidence_accept",
            accept_evidence,
        ),
        (
            Feature::ComplianceDomainRead,
            "served_compliance_catalog",
            read_compliance,
        ),
        (
            Feature::ComplianceDomainManage,
            "served_compliance_catalog_manage",
            manage_compliance,
        ),
        (
            Feature::BenefitCatalogRead,
            "served_benefit_catalog",
            read_benefits,
        ),
        (
            Feature::BenefitCatalogManage,
            "served_benefit_catalog_manage",
            manage_benefits,
        ),
        (
            Feature::EvaluationRead,
            "served_evaluation_cycles",
            read_cycles,
        ),
        (
            Feature::EvaluationManage,
            "served_evaluation_cycle_create",
            manage_cycles,
        ),
        (
            Feature::AuditLogRead,
            "served_location_consent_ledger",
            ledger,
        ),
        (
            Feature::IntegrityFindingsRead,
            "served_integrity_findings",
            read_findings,
        ),
        (
            Feature::IntegrityFindingTriage,
            "served_integrity_triage",
            triage_findings,
        ),
    ]
    .into_iter()
    .chain(equipment::served(principal, registry, rentals))
    {
        if allowed
            && let Some(cap) = response
                .capabilities
                .iter()
                .find(|cap| cap.feature == feature.as_str())
                .cloned()
        {
            response.capabilities.push(MeAuthzCapability {
                feature: name.to_owned(),
                ..cap
            });
        }
    }
    // Personal reviews need no grant (the enrollment names the reviewer), so
    // there is no held capability to copy: an invited employee holds none.
    if evaluation_tasks {
        let audience = principal.session_branches();
        response.capabilities.push(MeAuthzCapability {
            feature: "served_evaluation_tasks".to_owned(),
            permission: PermissionLevel::Allow.as_str().to_owned(),
            org_wide: audience.is_all(),
            scoped: false,
            branch_scope: audience.into(),
            source: CapabilitySource::Enrollment,
        });
    }
    response
}

#[cfg(test)]
mod me_authz_org_wide_tests {
    use super::*;
    use console_kernel_core::BranchId;
    use console_kernel_core::BranchScope;
    use console_kernel_core::OrgId;
    use console_kernel_core::UserId;
    use console_platform_authz::EffectiveFeatureGrant;
    use console_platform_authz::Feature;
    use console_platform_authz::PermissionLevel;
    use console_platform_authz::Principal;
    use console_platform_authz::Role;
    use std::collections::BTreeSet;

    #[test]
    fn documents_and_mail_settings_require_the_served_binary_and_owning_permission() {
        let admin = Principal::new(
            UserId::new(),
            OrgId::one(),
            BTreeSet::from([Role::SuperAdmin]),
            BranchScope::All,
        );
        let contains = |p: &Principal, served, feature| {
            served_authz_projection(
                p,
                ServedModules {
                    documents: served,
                    mail: served,
                    ..Default::default()
                },
            )
            .capabilities
            .iter()
            .any(|cap| cap.feature == feature)
        };
        let no_roles = Principal::new(
            UserId::new(),
            OrgId::one(),
            BTreeSet::new(),
            BranchScope::All,
        );
        for feature in ["documents", "served_mail_settings"] {
            assert!(!contains(&admin, false, feature));
            assert!(contains(&admin, true, feature));
            assert!(!contains(&no_roles, true, feature));
        }
    }

    /// Every flag spelled out, so a new served module fails to compile here until
    /// its entries are checked against a caller holding nothing.
    fn every_module() -> ServedModules {
        ServedModules {
            work_orders: true,
            equipment: (true, true),
            mail: true,
            notification_center: true,
            documents: true,
            analytics_projection: true,
            integrity: (true, true),
            ledger: true,
            evidence: (true, true, true),
            compliance: (true, true),
            consulting: (true, true),
            benefits: (true, true),
            support: (true, true, true),
            notices: (true, true),
            reporting: (true, true),
            inspections: (true, true),
            calendar: true,
            polls: true,
            sales: true,
            evaluation_tasks: true,
            evaluation_cycles: (true, true),
        }
    }

    /// `(feature, source)` of every entry, as the wire carries them.
    fn offered(roles: BTreeSet<Role>) -> Vec<(String, String)> {
        let principal = Principal::new(UserId::new(), OrgId::one(), roles, BranchScope::All);
        let json =
            serde_json::to_value(served_authz_projection(&principal, every_module())).unwrap();
        let text = |value: &serde_json::Value| value.as_str().unwrap_or("unmarked").to_owned();
        json["capabilities"]
            .as_array()
            .unwrap()
            .iter()
            .map(|cap| (text(&cap["feature"]), text(&cap["source"])))
            .collect()
    }

    /// A caller holding no grant is offered only what a record names it for; each
    /// such entry must say so, or the console takes it for a grant and reads
    /// screens the server refuses this caller.
    #[test]
    fn an_entry_offered_without_a_held_grant_says_enrollment() {
        let unheld = offered(BTreeSet::new());
        assert!(
            unheld
                .iter()
                .any(|(feature, _)| feature == "served_evaluation_tasks"),
            "{unheld:?}"
        );
        for (feature, source) in &unheld {
            assert_eq!(source, "enrollment", "{feature}");
        }
    }

    /// `enrollment` is exactly what a caller holding nothing is still offered;
    /// every other entry a grant holder sees rests on a held grant.
    #[test]
    fn source_says_whether_an_entry_rests_on_a_held_grant() {
        let unheld: BTreeSet<_> = offered(BTreeSet::new())
            .into_iter()
            .map(|(feature, _)| feature)
            .collect();
        let held = offered(BTreeSet::from([Role::SuperAdmin]));
        assert!(held.len() > unheld.len(), "{held:?}");
        for (feature, source) in held {
            let expected = if unheld.contains(&feature) {
                "enrollment"
            } else {
                "grant"
            };
            assert_eq!(source, expected, "{feature}");
        }
    }

    fn period_lock(principal: &Principal) -> Option<bool> {
        me_authz_projection(principal)
            .capabilities
            .into_iter()
            .find(|cap| cap.feature == "period_lock_manage")
            .map(|cap| cap.org_wide)
    }

    /// `org_wide` is exactly the org-wide period-lock handler's gate.
    #[test]
    fn org_wide_matches_the_org_wide_gate() {
        let branch = BranchId::new();
        let admin = Principal::new(
            UserId::new(),
            OrgId::one(),
            BTreeSet::from([Role::Admin]),
            BranchScope::single(branch),
        );
        // A branch ADMIN holds period_lock_manage per branch (attendance close),
        // but the org-wide period-lock screen refuses it.
        assert_eq!(period_lock(&admin), Some(false));
        for role in [Role::SuperAdmin, Role::Executive] {
            let leader = Principal::new(
                UserId::new(),
                OrgId::one(),
                BTreeSet::from([role]),
                BranchScope::All,
            );
            assert_eq!(period_lock(&leader), Some(true), "{role:?}");
        }
        // An org-wide custom grant at `limited` is advertised (limited, all) but the
        // handler needs `allow`, so it is not org-wide.
        let limited = Principal::new(
            UserId::new(),
            OrgId::one(),
            BTreeSet::from([Role::Member]),
            BranchScope::All,
        )
        .with_effective_feature_grants(vec![EffectiveFeatureGrant::new(
            Feature::PeriodLockManage,
            PermissionLevel::Limited,
            BranchScope::All,
        )]);
        assert_eq!(period_lock(&limited), Some(false));
    }
}

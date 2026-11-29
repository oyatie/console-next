//! The pilot bridge to the existing doors: every operation key Cedar allows a
//! held grant on its own scope node becomes an [`EffectiveFeatureGrant`] over
//! the branches that node covers, and the principal's branch scope widens by
//! the same branches. The doors keep their branch checks, so a grant reaches
//! exactly its legal entity / workplace (or the tenant). AX-5: the same decisions are
//! also kept per scope node ([`Projection::scoped`]); the HR doors decide per
//! resource over those, so a legal-entity, workplace or department grant reaches its people
//! whatever their legacy branch.

use console_kernel_core::{BranchScope, KernelError, OrgId};
use std::sync::OnceLock;

use super::catalog::Domain;
use super::cedar::{AccessEngineError, AccessSlice};
use super::model::{AccessSubject, ScopeGrant, union_branches};
use super::tags::tagged;
use crate::{EffectiveFeatureGrant, Feature, PermissionLevel};

/// The loaded request subject and its lazily compiled Cedar policy slice.
#[derive(Debug)]
pub struct AccessSnapshot {
    subject: AccessSubject,
    slice: OnceLock<Result<AccessSlice, AccessEngineError>>,
}

impl AccessSnapshot {
    pub fn new(subject: AccessSubject) -> Self {
        Self {
            subject,
            slice: OnceLock::new(),
        }
    }

    pub fn subject(&self) -> &AccessSubject {
        &self.subject
    }

    pub fn permissions(
        &self,
        org: OrgId,
        actor: uuid::Uuid,
    ) -> Result<(&AccessSubject, &AccessSlice), KernelError> {
        if self.subject.org != org || self.subject.account != actor {
            return Err(KernelError::forbidden(
                "authorization snapshot identity mismatch",
            ));
        }
        let slice = self
            .slice()
            .map_err(|e| KernelError::internal(format!("Cedar facts unavailable: {e}")))?;
        Ok((&self.subject, slice))
    }

    pub fn slice(&self) -> Result<&AccessSlice, AccessEngineError> {
        self.slice
            .get_or_init(|| AccessSlice::compile(&self.subject))
            .as_ref()
            .map_err(Clone::clone)
    }
}

/// What a subject's grants add to its principal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Projection {
    pub grants: Vec<EffectiveFeatureGrant>,
    pub branches: BranchScope,
    /// AX-5: each operation key Cedar allowed on a grant's own node.
    pub scoped: Vec<ScopeGrant>,
    /// Engine refusals (each one denied what it touched); for the caller's log.
    pub errors: Vec<AccessEngineError>,
}

impl Projection {
    fn empty() -> Self {
        Self {
            grants: Vec::new(),
            branches: BranchScope::Branches(Default::default()),
            scoped: Vec::new(),
            errors: Vec::new(),
        }
    }
}

/// Tenant-level domains: their keys are capabilities over the whole tenant
/// (who may grant, read the audit trail, change settings), not rows in a
/// branch. A grant in one of them never moves the branch scope the data doors
/// filter by — otherwise a company-wide access-management grant turned the holder
/// of an HR grant scoped to a legal entity into an all-branch principal that the org-wide HR
/// gate then refused (governance-02).
const fn moves_data_scope(domain: Domain) -> bool {
    !matches!(
        domain,
        Domain::Access
            | Domain::Audit
            | Domain::Settings
            | Domain::Retention
            | Domain::Tenant
            | Domain::SupportAccess
            | Domain::Consulting
            | Domain::ConsultingActions
            | Domain::TodoRequest
    )
}

/// Project `subject`'s held grants. The ops account projects nothing: its
/// break-glass access is the platform policy, not a grant.
///
/// The principal's branch scope widens by the data-domain grants only; a
/// subject holding nothing but tenant-level grants widens by those, so it
/// keeps a scope to act in. A domain that reads nothing ([`Domain::reads`])
/// widens by none.
// one scalar branch scope per principal; a TENANT grant in an
// org-wide-gated data domain next to a narrower one still cannot satisfy both
// doors. AX-5 (Cedar at each door) removes the scalar.
#[must_use]
pub fn project(subject: &AccessSubject) -> Projection {
    project_with_access(&AccessSnapshot::new(subject.clone()))
}

pub fn project_with_access(access: &AccessSnapshot) -> Projection {
    let subject = access.subject();
    let mut out = Projection::empty();
    if subject.is_ops || subject.grants.is_empty() {
        return out;
    }
    let slice = match access.slice() {
        Ok(slice) => slice,
        Err(err) => {
            out.errors.push(err);
            return out;
        }
    };
    let mut tenant_level = BranchScope::Branches(Default::default());
    let mut any_data = false;
    for grant in &subject.grants {
        let mut any = false;
        let mut data = false;
        for (feature, domain, level) in tagged() {
            let in_line = grant
                .lines
                .iter()
                .any(|l| l.domain == domain && l.levels.contains(&level));
            if !in_line {
                continue;
            }
            match slice.allows(feature.as_str(), &grant.scope) {
                Ok(true) => {
                    any |= domain.reads();
                    if let Some(node) = grant.scope.node() {
                        out.scoped.push(ScopeGrant {
                            feature,
                            kind: node.kind,
                            id: node.id,
                        });
                    }
                    data |= moves_data_scope(domain);
                    out.grants.push(EffectiveFeatureGrant::new(
                        feature,
                        PermissionLevel::Allow,
                        grant.branches.clone(),
                    ));
                }
                Ok(false) => {}
                Err(err) => out.errors.push(err),
            }
        }
        if data {
            any_data = true;
            out.branches = union_branches(&out.branches, &grant.branches);
        } else if any {
            tenant_level = union_branches(&tenant_level, &grant.branches);
        }
    }
    if !any_data {
        out.branches = tenant_level;
    }
    // Holding any grant makes the account a working member: the bare
    // tenant-membership door (`Login`, which no role line can name) opens over
    // the projected scope. Without it a roleless holder (AX-0, governance-01)
    // was refused the branch list and every other membership read.
    if !out.grants.is_empty() {
        out.grants.push(EffectiveFeatureGrant::new(
            Feature::Login,
            PermissionLevel::Allow,
            out.branches.clone(),
        ));
    }
    out
}

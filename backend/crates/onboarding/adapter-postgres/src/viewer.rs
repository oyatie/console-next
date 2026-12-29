//! Setup decisions use the same live Cedar slice as the record's own door.
use console_kernel_core::ErrorKind;
use console_onboarding_domain::Checklist;
use console_platform_authz::access::{
    AccessSlice, AccessSubject, Domain, Level, NodePath, load_access_subject,
};
use sqlx::{Postgres, Transaction};
use std::collections::HashMap;

use crate::{OnboardingActor, PgOnboardingError, refused};

pub(crate) async fn load_permissions(
    tx: &mut Transaction<'_, Postgres>,
    actor: &OnboardingActor,
) -> Result<(AccessSubject, AccessSlice), PgOnboardingError> {
    let subject = load_access_subject(
        tx,
        actor.org,
        *actor.user.as_uuid(),
        time::OffsetDateTime::now_utc(),
    )
    .await?;
    let slice = AccessSlice::compile(&subject).map_err(|_| {
        refused(
            ErrorKind::Forbidden,
            "forbidden",
            Some("request_setup_permission"),
        )
    })?;
    Ok((subject, slice))
}

pub(crate) fn apply_permissions(
    subject: &AccessSubject,
    slice: &AccessSlice,
    checklist: &mut Checklist,
) -> Result<(), PgOnboardingError> {
    let readable = subject.grants.iter().any(|g| {
        g.lines.iter().any(|line| {
            line.domain.reads()
                && line.levels.iter().any(|level| {
                    slice.allows(
                        &format!("{}::{}", line.domain.as_str(), level.as_str()),
                        &g.scope,
                    ) == Ok(true)
                })
        })
    }) || slice.allows("tenant::approve", &NodePath::tenant(subject.org))
        == Ok(true);
    if !readable {
        return Err(refused(
            ErrorKind::Forbidden,
            "forbidden",
            Some("request_setup_permission"),
        ));
    }
    let tenant = NodePath::tenant(subject.org);
    // The steps ask the same few questions over and over, and each is a Cedar evaluation of its own.
    let mut answers = HashMap::new();
    let mut allows = |action: &'static str, scope: &NodePath| {
        *answers
            .entry((action, scope.0.clone()))
            .or_insert_with(|| slice.allows(action, scope) == Ok(true))
    };
    for step in &mut checklist.steps {
        step.can_act = if matches!(step.needs, "tenant_ops" | "own_account") {
            // Going live can be given to a colleague; the other owner steps stay with the owner account.
            (subject.is_ops || step.key == "golive") && allows("tenant::approve", &tenant)
        } else if matches!(step.key, "entity" | "roles" | "logins") {
            allows(step.needs, &tenant)
        } else {
            std::iter::once(&tenant)
                .chain(subject.grants.iter().map(|g| &g.scope))
                .any(|scope| allows(step.needs, scope))
        };
        step.skippable &= allows(step.needs, &tenant);
        // Settings editors can record the same confirmation. Only attendance approval can skip it.
        if step.key == "overtime"
            && !step.can_act
            && subject
                .grants
                .iter()
                .any(|g| allows("settings::edit", &g.scope))
        {
            step.can_act = true;
            step.needs = "settings::edit";
        }
    }
    Ok(())
}

/// The preview and the start of operations: the owner account, or a colleague holding
/// `tenant::approve` over the whole tenant.
pub(crate) async fn require_go_live(
    tx: &mut Transaction<'_, Postgres>,
    actor: &OnboardingActor,
) -> Result<(), PgOnboardingError> {
    require_tenant_approve(&load_actor(tx, actor).await?, "request_setup_permission")
}

/// These acts belong to the contracting ops holder, never to a delegated tenant grant.
pub(crate) async fn require_ops(
    tx: &mut Transaction<'_, Postgres>,
    actor: &OnboardingActor,
) -> Result<(), PgOnboardingError> {
    let mut subject = load_actor(tx, actor).await?;
    subject.grants.clear();
    require_tenant_approve(&subject, "tenant_ops_required")
}

async fn load_actor(
    tx: &mut Transaction<'_, Postgres>,
    actor: &OnboardingActor,
) -> Result<AccessSubject, PgOnboardingError> {
    Ok(load_access_subject(
        tx,
        actor.org,
        *actor.user.as_uuid(),
        time::OffsetDateTime::now_utc(),
    )
    .await?)
}

fn require_tenant_approve(
    subject: &AccessSubject,
    remedy: &'static str,
) -> Result<(), PgOnboardingError> {
    let allowed = AccessSlice::compile(subject)
        .and_then(|slice| slice.allows("tenant::approve", &NodePath::tenant(subject.org)))
        .unwrap_or(false);
    if allowed {
        Ok(())
    } else {
        Err(refused(ErrorKind::Forbidden, "forbidden", Some(remedy)))
    }
}

pub(crate) async fn require_step(
    tx: &mut Transaction<'_, Postgres>,
    actor: &OnboardingActor,
    step: &str,
) -> Result<(), PgOnboardingError> {
    let (domain, level) = match step {
        "org" => (Domain::Org, Level::Edit),
        "employees" => (Domain::HrBasic, Level::Edit),
        "roles" => (Domain::Access, Level::Edit),
        "overtime" => (Domain::Attendance, Level::Approve),
        _ => return Err(refused(ErrorKind::Validation, "step_not_skippable", None)),
    };
    let subject = load_access_subject(
        tx,
        actor.org,
        *actor.user.as_uuid(),
        time::OffsetDateTime::now_utc(),
    )
    .await?;
    let slice = AccessSlice::compile(&subject).map_err(|_| {
        refused(
            ErrorKind::Forbidden,
            "forbidden",
            Some("request_setup_permission"),
        )
    })?;
    // Skips are tenant-wide choices; a scoped grant cannot complete the tenant's step.
    if slice.allows(
        &format!("{}::{}", domain.as_str(), level.as_str()),
        &NodePath::tenant(subject.org),
    ) != Ok(true)
    {
        return Err(refused(
            ErrorKind::Forbidden,
            "forbidden",
            Some("request_setup_permission"),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use console_kernel_core::{BranchScope, OrgId, TenantPhase};
    use console_onboarding_domain::{SetupFacts, checklist};
    use console_platform_authz::access::{AccessSubject, HeldGrant, RoleLine};
    use uuid::Uuid;

    fn subject() -> AccessSubject {
        AccessSubject {
            org: OrgId::new(),
            account: Uuid::new_v4(),
            is_ops: false,
            phase: TenantPhase::Setup,
            grants: Vec::new(),
        }
    }

    #[test]
    fn no_setup_grant_is_forbidden_and_does_not_change_permissions() {
        let s = subject();
        let mut c = checklist(&SetupFacts::default());
        let before = c.clone();
        assert!(matches!(
            apply_permissions(&s, &AccessSlice::compile(&s).unwrap(), &mut c),
            Err(PgOnboardingError::Refused {
                kind: ErrorKind::Forbidden,
                code: "forbidden",
                remedy: Some("request_setup_permission"),
                ..
            })
        ));
        assert_eq!(before, c);
    }

    #[test]
    fn an_hr_edit_grant_only_arms_the_employee_step() {
        let mut s = subject();
        s.grants.push(HeldGrant {
            grant_id: Uuid::new_v4(),
            role_id: Uuid::new_v4(),
            role_version: 1,
            lines: vec![RoleLine {
                domain: Domain::HrBasic,
                levels: vec![Level::Edit],
            }],
            scope: NodePath::tenant(s.org),
            branches: BranchScope::All,
        });
        let mut c = checklist(&SetupFacts::default());
        apply_permissions(&s, &AccessSlice::compile(&s).unwrap(), &mut c).unwrap();
        assert_eq!(
            c.steps
                .iter()
                .filter(|s| s.can_act)
                .map(|s| s.key)
                .collect::<Vec<_>>(),
            vec!["employees"]
        );
        assert_eq!(c.steps[0].needs, "org::edit");
    }
}

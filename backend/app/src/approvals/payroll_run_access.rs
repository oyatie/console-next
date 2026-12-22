// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll run approval visibility, pay-group scope, delegation, and Cedar fact evaluation.
use super::super::db;
use console_kernel_core::KernelError;
use console_platform_authz::{Principal, cedar_pbac::actions::approval_document_list};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;

/// Where one user's payroll grant reaches: every run outside a pay group when
/// it is tenant-wide, and the pay groups Cedar permits.
#[derive(Default)]
struct Reach {
    tenant: bool,
    groups: Vec<Uuid>,
    excluded: std::collections::HashSet<Uuid>,
}

impl Reach {
    /// The per-run rule the decision write applies: the run's pay group, or
    /// tenant authority for a run outside any pay group.
    fn covers(&self, pay_group: Option<Uuid>, run: Uuid) -> bool {
        pay_group.map_or(self.tenant, |group| {
            self.groups.contains(&group) && !self.excluded.contains(&run)
        })
    }
}

type Facts = console_platform_authz::cedar_pbac::visible::DecisionFacts;

struct Delegator {
    id: Uuid,
    name: String,
    manage: Reach,
    facts: Facts,
}

pub(super) struct PayrollAccess {
    pub(super) read: bool,
    pub(super) read_groups: Vec<Uuid>,
    own_read: Reach,
    manage: Reach,
    facts: Option<Facts>,
    delegators: Vec<Delegator>,
}

impl PayrollAccess {
    fn denied() -> Self {
        Self {
            read: false,
            read_groups: Vec::new(),
            own_read: Reach::default(),
            manage: Reach::default(),
            facts: None,
            delegators: Vec::new(),
        }
    }
}

/// Whether `facts` hold the grant the step's role key names, if it names one,
/// over the run's pay group entity (tenant-wide outside any pay group).
#[cfg(feature = "payroll")]
fn holds_step_grant(
    facts: Option<&Facts>,
    org: Uuid,
    entity: Option<Uuid>,
    role_key: Option<&str>,
) -> bool {
    use console_payroll_adapter_postgres::approval_steps::{holds_grant, step_required_grant};
    let grant = role_key.and_then(step_required_grant);
    facts.is_some_and(|f| holds_grant(f, org, entity, grant))
}

#[cfg(not(feature = "payroll"))]
fn holds_step_grant(
    _facts: Option<&Facts>,
    _org: Uuid,
    _entity: Option<Uuid>,
    _role_key: Option<&str>,
) -> bool {
    false
}

#[cfg(feature = "payroll")]
async fn reach_in_tx(
    tx: &mut Tx<'_>,
    facts: &console_platform_authz::cedar_pbac::visible::DecisionFacts,
    org: console_kernel_core::OrgId,
    action: &str,
    feature: console_platform_authz::Feature,
    run: Option<Uuid>,
) -> Result<Reach, KernelError> {
    use console_payroll_adapter_postgres::pay_groups::RlsPayGroupFacts;
    use console_platform_authz::access::{NodeKind, NodeRef};
    let tenant = NodeRef {
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    };
    let tenant = facts.authorize(action, tenant).unwrap_or(false);
    let groups = facts
        .visible_pay_groups(tx, feature, &RlsPayGroupFacts)
        .await?;
    let excluded = if tenant {
        Default::default()
    } else {
        console_payroll_adapter_postgres::pay_groups::incomplete_runs_in_tx(
            tx, facts, feature, &groups, run,
        )
        .await?
    };
    Ok(Reach {
        tenant,
        groups,
        excluded,
    })
}

/// `run` narrows the whole-run checks to the one run a document read opens; a page
/// checks every run the inbox lists.
#[cfg(feature = "payroll")]
pub(super) async fn resolve_access(
    tx: &mut Tx<'_>,
    p: &Principal,
    run: Option<Uuid>,
) -> Result<PayrollAccess, KernelError> {
    use console_platform_authz::{Feature, cedar_pbac::visible::load_facts};

    let access = load_facts(tx, p.org_id, *p.user_id.as_uuid())
        .await
        .map_err(db)?;
    if access
        .access_permissions(p.org_id, *p.user_id.as_uuid())
        .is_err()
    {
        return Ok(PayrollAccess::denied());
    }
    let own_read = reach_in_tx(
        tx,
        &access,
        p.org_id,
        "payroll_run_read",
        Feature::PayrollRunRead,
        run,
    )
    .await?;
    let manage = reach_in_tx(
        tx,
        &access,
        p.org_id,
        "payroll_run_manage",
        Feature::PayrollRunManage,
        run,
    )
    .await?;

    // Delegation dates are KST calendar days; a deactivated delegator lends nothing.
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT d.delegator_user_id, coalesce(u.display_name, '') \
         FROM approval_delegations d \
         JOIN users a ON a.org_id = d.org_id AND a.id = d.delegator_user_id AND a.is_active \
         LEFT JOIN person_accounts_current u ON u.id = d.delegator_user_id AND u.org_id = d.org_id \
         WHERE d.org_id = $1 AND d.delegate_user_id = $2 \
           AND d.valid_from <= $3 AND d.valid_to >= $3 \
           AND d.revoked_at IS NULL \
           AND (d.doc_classes IS NULL OR 'payroll_run' = ANY(d.doc_classes)) \
           AND COALESCE((SELECT pol.allow_delegation FROM approval_policies pol \
                         WHERE pol.org_id = $1 AND pol.doc_class = 'payroll_run' AND pol.active = true \
                         ORDER BY pol.version DESC LIMIT 1), true) \
         ORDER BY d.created_at DESC",
    )
    .bind(p.org_id.as_uuid())
    .bind(p.user_id.as_uuid())
    .bind(console_payroll_adapter_postgres::approval_steps::today_kst())
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;

    let mut delegators = Vec::new();
    for (id, name) in rows {
        // A delegator whose facts no longer load lends nothing and breaks no read.
        let Ok(facts) = load_facts(tx, p.org_id, id).await else {
            continue;
        };
        let manage = reach_in_tx(
            tx,
            &facts,
            p.org_id,
            "payroll_run_manage",
            Feature::PayrollRunManage,
            run,
        )
        .await?;
        if manage.tenant || !manage.groups.is_empty() {
            delegators.push(Delegator {
                id,
                name,
                manage,
                facts,
            });
        }
    }
    // A delegate reads what their delegators may decide.
    let mut read_groups = own_read.groups.clone();
    for group in delegators.iter().flat_map(|d| &d.manage.groups) {
        if !read_groups.contains(group) {
            read_groups.push(*group);
        }
    }
    let read_tenant = own_read.tenant || delegators.iter().any(|d| d.manage.tenant);
    Ok(PayrollAccess {
        read: read_tenant || !read_groups.is_empty(),
        read_groups,
        own_read,
        manage,
        facts: Some(access),
        delegators,
    })
}

#[cfg(not(feature = "payroll"))]
pub(super) async fn resolve_access(
    _tx: &mut Tx<'_>,
    _p: &Principal,
    _run: Option<Uuid>,
) -> Result<PayrollAccess, KernelError> {
    Ok(PayrollAccess::denied())
}

/// The run's approval facts, its refusal, and the delegator whose authority
/// the reader would decide it on, if not their own.
pub(super) type RunAccess = (
    approval_document_list::Facts,
    Option<String>,
    Option<(Uuid, String)>,
);

pub(super) fn evaluate_facts(
    row: &PgRow,
    p: &Principal,
    perm: &PayrollAccess,
) -> Result<RunAccess, KernelError> {
    let run: Uuid = row.try_get("id").map_err(db)?;
    let run_status: String = row.try_get("status").map_err(db)?;
    let submitted_by: Uuid = row.try_get("submitted_by").map_err(db)?;
    let pay_group_id: Option<Uuid> = row.try_get("pay_group_id").map_err(db)?;
    let bound: bool = row.try_get("bound").map_err(db)?;
    let same_submitter: bool = row.try_get("same_submitter").map_err(db)?;
    let current_repeated: bool = row.try_get("current_round_repeated").map_err(db)?;
    let any_participant: bool = row.try_get("any_round_participant").map_err(db)?;
    let current_assigned: Option<Uuid> = row.try_get("current_assigned_id").map_err(db)?;
    let current_eligible: Option<Vec<Uuid>> = row.try_get("current_eligible_ids").map_err(db)?;
    let role_key: Option<String> = row.try_get("current_role_key").map_err(db)?;
    let entity: Option<Uuid> = row.try_get("pay_group_entity_id").map_err(db)?;
    let org = *p.org_id.as_uuid();
    let holds = |facts: Option<&Facts>| holds_step_grant(facts, org, entity, role_key.as_deref());
    let completed = run_status != "SUBMITTED";
    let actor_uuid = *p.user_id.as_uuid();
    // The step's named holders, as the decision write resolves them.
    let holders: Vec<Uuid> = match current_eligible {
        Some(ids) if !ids.is_empty() => ids,
        _ => current_assigned.into_iter().collect(),
    };
    let open_to = |user: Uuid| holders.is_empty() || holders.contains(&user);
    let own =
        perm.manage.covers(pay_group_id, run) && open_to(actor_uuid) && holds(perm.facts.as_ref());
    let acting_for = if own {
        None
    } else {
        perm.delegators
            .iter()
            .find(|d| {
                d.manage.covers(pay_group_id, run)
                    && (open_to(actor_uuid) || holders.contains(&d.id))
                    && holds(Some(&d.facts))
            })
            .map(|d| (d.id, d.name.clone()))
    };
    let can_manage_run = own || acting_for.is_some();
    let refusal = (!completed && !bound).then(|| "payroll.refuse.identity_unbound".to_owned());
    // A run outside any pay group is read only on tenant authority.
    let reads_run = perm.own_read.covers(pay_group_id, run)
        || perm
            .delegators
            .iter()
            .any(|d| d.manage.covers(pay_group_id, run));
    let facts = approval_document_list::Facts {
        read: perm.read && reads_run,
        requester: submitted_by == actor_uuid,
        participant: if completed {
            any_participant
        } else {
            current_repeated
        },
        can_review: can_manage_run && !same_submitter,
        completed,
    };
    Ok((facts, refusal, acting_for))
}

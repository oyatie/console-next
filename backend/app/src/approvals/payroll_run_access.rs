// SPDX-License-Identifier: LicenseRef-Proprietary
//! Payroll run approval visibility, pay-group scope, delegation, and Cedar fact evaluation.
use super::super::db;
use console_kernel_core::KernelError;
use console_platform_authz::{Principal, cedar_pbac::actions::approval_document_list};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use uuid::Uuid;

type Tx<'a> = Transaction<'a, Postgres>;

pub(super) struct PayrollAccess {
    pub(super) read: bool,
    pub(super) can_manage: bool,
    pub(super) via_delegation: bool,
    pub(super) delegator: Option<(Uuid, String)>,
    pub(super) delegator_ids: Vec<Uuid>,
    pub(super) read_groups: Vec<Uuid>,
    pub(super) manage_groups: Vec<Uuid>,
}

impl PayrollAccess {
    fn denied() -> Self {
        Self {
            read: false,
            can_manage: false,
            via_delegation: false,
            delegator: None,
            delegator_ids: Vec::new(),
            read_groups: Vec::new(),
            manage_groups: Vec::new(),
        }
    }
}

#[cfg(feature = "payroll")]
pub(super) async fn resolve_access(
    tx: &mut Tx<'_>,
    p: &Principal,
) -> Result<PayrollAccess, KernelError> {
    use console_payroll_adapter_postgres::pay_groups::RlsPayGroupFacts;
    use console_platform_authz::{
        Feature,
        access::{NodeKind, NodeRef},
        cedar_pbac::visible::load_facts,
    };

    let access = load_facts(tx, p.org_id, *p.user_id.as_uuid())
        .await
        .map_err(db)?;
    if access
        .access_permissions(p.org_id, *p.user_id.as_uuid())
        .is_err()
    {
        return Ok(PayrollAccess::denied());
    }
    let node = NodeRef {
        kind: NodeKind::Tenant,
        id: *p.org_id.as_uuid(),
    };
    let mut read = access.authorize("payroll_run_read", node).unwrap_or(false);
    let mut can_manage = access
        .authorize("payroll_run_manage", node)
        .unwrap_or(false);
    let mut read_groups = if read {
        access
            .visible_pay_groups(tx, Feature::PayrollRunRead, &RlsPayGroupFacts)
            .await
            .map_err(db)?
    } else {
        Vec::new()
    };
    let mut manage_groups = if can_manage {
        access
            .visible_pay_groups(tx, Feature::PayrollRunManage, &RlsPayGroupFacts)
            .await
            .map_err(db)?
    } else {
        Vec::new()
    };
    let mut via_delegation = false;
    let mut delegator = None;
    let mut delegator_ids = Vec::new();

    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT d.delegator_user_id, coalesce(u.display_name, '') \
         FROM approval_delegations d \
         LEFT JOIN person_accounts_current u ON u.id = d.delegator_user_id AND u.org_id = d.org_id \
         WHERE d.org_id = $1 AND d.delegate_user_id = $2 \
           AND d.valid_from <= CURRENT_DATE AND d.valid_to >= CURRENT_DATE \
           AND d.revoked_at IS NULL \
           AND (d.doc_classes IS NULL OR 'payroll_run' = ANY(d.doc_classes)) \
           AND COALESCE((SELECT pol.allow_delegation FROM approval_policies pol \
                         WHERE pol.org_id = $1 AND pol.doc_class = 'payroll_run' AND pol.active = true \
                         ORDER BY pol.version DESC LIMIT 1), true) \
         ORDER BY d.created_at DESC",
    )
    .bind(p.org_id.as_uuid())
    .bind(p.user_id.as_uuid())
    .fetch_all(tx.as_mut())
    .await
    .map_err(db)?;

    for (del_id, del_name) in rows {
        let del_access = load_facts(tx, p.org_id, del_id).await.map_err(db)?;
        if del_access
            .authorize("payroll_run_manage", node)
            .unwrap_or(false)
        {
            delegator_ids.push(del_id);
            let del_manage = del_access
                .visible_pay_groups(tx, Feature::PayrollRunManage, &RlsPayGroupFacts)
                .await
                .map_err(db)?;
            for g in &del_manage {
                if !manage_groups.contains(g) {
                    manage_groups.push(*g);
                }
                if !read_groups.contains(g) {
                    read_groups.push(*g);
                }
            }
            if delegator.is_none() {
                delegator = Some((del_id, del_name));
            }
            if !can_manage {
                can_manage = true;
                read = true;
                via_delegation = true;
            }
        }
    }
    Ok(PayrollAccess {
        read,
        can_manage,
        via_delegation,
        delegator,
        delegator_ids,
        read_groups,
        manage_groups,
    })
}

#[cfg(not(feature = "payroll"))]
pub(super) async fn resolve_access(
    _tx: &mut Tx<'_>,
    _p: &Principal,
) -> Result<PayrollAccess, KernelError> {
    Ok(PayrollAccess::denied())
}

pub(super) fn evaluate_facts(
    row: &PgRow,
    p: &Principal,
    perm: &PayrollAccess,
) -> Result<(approval_document_list::Facts, Option<String>), KernelError> {
    let run_status: String = row.try_get("status").map_err(db)?;
    let submitted_by: Uuid = row.try_get("submitted_by").map_err(db)?;
    let pay_group_id: Option<Uuid> = row.try_get("pay_group_id").map_err(db)?;
    let bound: bool = row.try_get("bound").map_err(db)?;
    let same_submitter: bool = row.try_get("same_submitter").map_err(db)?;
    let current_repeated: bool = row.try_get("current_round_repeated").map_err(db)?;
    let any_participant: bool = row.try_get("any_round_participant").map_err(db)?;
    let current_assigned: Option<Uuid> = row.try_get("current_assigned_id").map_err(db)?;
    let current_eligible: Option<Vec<Uuid>> = row.try_get("current_eligible_ids").map_err(db)?;
    let completed = run_status != "SUBMITTED";
    let actor_uuid = *p.user_id.as_uuid();
    let step_eligible = match current_eligible.as_deref() {
        Some(ids) if !ids.is_empty() => {
            ids.contains(&actor_uuid) || ids.iter().any(|h| perm.delegator_ids.contains(h))
        }
        _ => current_assigned.is_none_or(|a| a == actor_uuid || perm.delegator_ids.contains(&a)),
    };
    let can_manage_run = perm.can_manage
        && step_eligible
        && pay_group_id.is_none_or(|gid| perm.manage_groups.contains(&gid));
    let refusal = (!completed && !bound).then(|| "payroll.refuse.identity_unbound".to_owned());
    let facts = approval_document_list::Facts {
        read: perm.read,
        requester: submitted_by == actor_uuid,
        participant: if completed {
            any_participant
        } else {
            current_repeated
        },
        can_review: can_manage_run && !same_submitter,
        completed,
    };
    Ok((facts, refusal))
}

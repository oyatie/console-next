// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may read, or change, what a person is paid. Staff records are kept by people who do not run
//! the payroll: the amount and its unit leave the server only for a holder of the payroll right over
//! that person, or for the person themselves. Whoever registers someone types a first amount; one
//! that is recorded changes only by the payroll right.

use std::collections::{HashMap, HashSet};

use console_kernel_core::{OrgId, UserId};
use console_platform_authz::cedar_pbac::visible::{DecisionFacts, load_facts};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_org_conn;
use http::StatusCode;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::authz::{hr_reach, people_in_reach};
use crate::corrections::refusal;
use crate::directory::access_log::actor_employee_id;
use crate::own_record::other_holders;
use crate::{HrError, HrService};

/// Whether a correction field says what a person is paid.
#[must_use]
pub fn is_pay_field(field: &str) -> bool {
    matches!(field, "base_pay" | "pay_unit")
}

/// Whether a change request's payload asks for another pay.
pub(crate) fn asks_for_pay(payload: &serde_json::Value) -> bool {
    payload
        .get("changes")
        .and_then(serde_json::Value::as_object)
        .is_some_and(|changes| changes.keys().any(|field| is_pay_field(field)))
}

/// 403 `pay_right_required`: the same answer whatever the amount is, so none can be guessed.
pub(crate) fn pay_right_required() -> HrError {
    refusal(
        StatusCode::FORBIDDEN,
        "pay_right_required",
        "this person's pay is recorded; only a holder of the payroll right over them reads or changes it",
    )
}

/// Of `people`, those whose pay the holder of `feature` reaches. Someone in a sensitive pay group is
/// reached only with the sensitive right as well, as payroll itself decides; so is someone whom a
/// company with such a group has in none yet, until they are placed in one.
async fn reached(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    feature: Feature,
    people: &[Uuid],
) -> Result<HashSet<Uuid>, HrError> {
    let Ok(reach) = hr_reach(principal, feature) else {
        return Ok(HashSet::new());
    };
    let mut open: HashSet<Uuid> = people_in_reach(tx, &reach, people)
        .await?
        .into_iter()
        .collect();
    let sensitive = sensitive_among(tx, *principal.org_id.as_uuid(), people).await?;
    if !sensitive.is_empty() {
        let facts = load_facts(tx, principal.org_id, *principal.user_id.as_uuid())
            .await
            .map_err(HrError::from_kernel)?;
        for (person, entity) in sensitive {
            if !reaches_sensitive(&facts, feature, entity)? {
                open.remove(&person);
            }
        }
    }
    Ok(open)
}

fn reaches_sensitive(
    facts: &DecisionFacts,
    feature: Feature,
    entity: Uuid,
) -> Result<bool, HrError> {
    facts
        .authorize_pay_group(feature, entity, true)
        .map_err(|error| HrError::internal(format!("pay decision unavailable: {error}")))
}

/// Of `people`, those whose pay takes the sensitive right, each with the company it is needed for.
pub(crate) async fn sensitive_among(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    people: &[Uuid],
) -> Result<HashMap<Uuid, Uuid>, HrError> {
    let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(concat!(
        "SELECT e.id, g.legal_entity_id FROM employees e",
        crate::assignment_lateral!(),
        " JOIN pay_groups g ON g.org_id = e.org_id AND g.legal_entity_id = ea.legal_entity_id \
          WHERE e.org_id = $1 AND e.id = ANY($2) AND COALESCE(g.sensitive, TRUE) \
            AND COALESCE((SELECT bool_or(m.pay_group_id = g.id) FROM employee_pay_group_assignments m \
                           JOIN pay_groups own ON own.org_id = m.org_id AND own.id = m.pay_group_id \
                          WHERE m.org_id = g.org_id AND m.employee_id = e.id AND m.superseded_at IS NULL \
                            AND own.legal_entity_id = g.legal_entity_id \
                            AND (m.effective_to_exclusive IS NULL OR m.effective_to_exclusive > $3)), TRUE)"
    ))
    .bind(org)
    .bind(people)
    .bind(crate::clock::today_kst())
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows.into_iter().collect())
}

/// Of `people`, those whose pay `principal` may read: over the payroll right, or the reader's own.
pub(crate) async fn pay_readable(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    people: &[Uuid],
) -> Result<HashSet<Uuid>, HrError> {
    if people.is_empty() {
        return Ok(HashSet::new());
    }
    let mut open = reached(tx, principal, Feature::PayrollRunRead, people).await?;
    open.extend(
        actor_employee_id(tx, principal)
            .await?
            .filter(|me| people.contains(me)),
    );
    Ok(open)
}

pub(crate) async fn may_read_pay(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    person: Uuid,
) -> Result<bool, HrError> {
    Ok(!pay_readable(tx, principal, &[person]).await?.is_empty())
}

/// Whether anybody but `me` may change `person`'s pay, as far as the owner account is not counted.
pub(crate) async fn somebody_else_may_change(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    me: UserId,
    person: Uuid,
) -> Result<bool, HrError> {
    let holders = other_holders(tx, org, me, person, Feature::PayrollRunManage).await?;
    let sensitive = sensitive_among(tx, *org.as_uuid(), &[person]).await?;
    let Some(company) = sensitive.get(&person) else {
        return Ok(!holders.is_empty());
    };
    for account in holders {
        let facts = load_facts(tx, org, account)
            .await
            .map_err(HrError::from_kernel)?;
        if reaches_sensitive(&facts, Feature::PayrollRunManage, *company)? {
            return Ok(true);
        }
    }
    Ok(false)
}

impl HrService {
    /// By company with a sensitive pay group, how many of `accounts` may change a pay in it.
    pub async fn sensitive_pay_deciders(
        &self,
        org: OrgId,
        accounts: Vec<Uuid>,
    ) -> Result<HashMap<Uuid, u64>, HrError> {
        with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let companies: Vec<Uuid> = sqlx::query_scalar(
                    "SELECT DISTINCT legal_entity_id FROM pay_groups \
                      WHERE org_id = $1 AND COALESCE(sensitive, TRUE)",
                )
                .bind(org.as_uuid())
                .fetch_all(tx.as_mut())
                .await?;
                let mut deciders: HashMap<Uuid, u64> =
                    companies.into_iter().map(|company| (company, 0)).collect();
                if deciders.is_empty() {
                    return Ok(deciders);
                }
                for account in accounts {
                    let facts = load_facts(tx, org, account)
                        .await
                        .map_err(HrError::from_kernel)?;
                    for (company, count) in &mut deciders {
                        *count += u64::from(reaches_sensitive(
                            &facts,
                            Feature::PayrollRunManage,
                            *company,
                        )?);
                    }
                }
                Ok(deciders)
            })
        })
        .await
    }

    /// Whether `principal` may read the pay of every one of `people` now.
    pub async fn may_read_pay_of(
        &self,
        principal: Principal,
        mut people: Vec<Uuid>,
    ) -> Result<bool, HrError> {
        people.sort_unstable();
        people.dedup();
        with_org_conn::<_, _, HrError>(&self.pool, principal.org_id, move |tx| {
            Box::pin(async move {
                Ok(pay_readable(tx, &principal, &people).await?.len() == people.len())
            })
        })
        .await
    }
}

/// Of `people`, those whose recorded pay `principal` may change.
pub(crate) async fn pay_changeable(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    people: &[Uuid],
) -> Result<HashSet<Uuid>, HrError> {
    reached(tx, principal, Feature::PayrollRunManage, people).await
}

/// Of `people`, those with a pay recorded, on the employment profile or in a contract.
async fn recorded(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    people: &[Uuid],
) -> Result<HashSet<Uuid>, HrError> {
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "SELECT p.employee_id FROM employee_employment_profiles p \
          WHERE p.org_id = $1 AND p.employee_id = ANY($2) \
            AND (p.base_pay IS NOT NULL OR p.base_pay_won IS NOT NULL OR p.pay_unit IS NOT NULL) \
         UNION SELECT c.employee_id FROM employee_contracts c \
          WHERE c.org_id = $1 AND c.employee_id = ANY($2)",
    )
    .bind(org)
    .bind(people)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(ids.into_iter().collect())
}

pub(crate) async fn pay_recorded(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    person: Uuid,
) -> Result<bool, HrError> {
    Ok(!recorded(tx, org, &[person]).await?.is_empty())
}

/// Of `people`, those whose pay `principal` may not write: one is recorded, and the payroll right is
/// missing. A first amount stays open to whoever registers the person.
pub(crate) async fn pay_closed(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    people: &[Uuid],
) -> Result<HashSet<Uuid>, HrError> {
    let mut closed = recorded(tx, *principal.org_id.as_uuid(), people).await?;
    if !closed.is_empty() {
        for person in pay_changeable(tx, principal, people).await? {
            closed.remove(&person);
        }
    }
    Ok(closed)
}

/// Before a write that names a pay, and before any comparison with the recorded one.
pub(crate) async fn guard_pay_change(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    person: Uuid,
) -> Result<(), HrError> {
    if pay_closed(tx, principal, &[person]).await?.is_empty() {
        Ok(())
    } else {
        Err(pay_right_required())
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! The initial legal placement accompanying a bulk transfer, in the same transaction, and its undo
//! when that transfer is taken back.
use console_entity_adapter_postgres::employment_hire::{
    Placed, initial_placement_start, take_back_first_in_tx, unit_placement,
};
use console_entity_adapter_postgres::employment_moves::open_workplace_entity;
use console_hr_domain::import::plan::ENTITY_UNDECIDED;
use console_hr_domain::lifecycle::event::NormalizedEmployeeLifecycleTransition;
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_kernel_core::{ChangeMode, KernelError};
use console_ontology_canonical_adapter_postgres::employment::undecide_company;
use console_platform_db::{PERIOD_LOCKED, PeriodLockDomain, lock_period_lock_key};
use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use super::prepare::PreparedLifecycleEvent;
use super::title_reason::coded;
use crate::HrError;
use crate::clock::today_kst;

pub(super) struct InitialPlacement {
    pub workplace: Uuid,
    pub from: Date,
}

/// The place a TRANSFER gives somebody who has had none since their hire date, with that date: the unit's.
pub(super) async fn first_place(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    transition: &NormalizedEmployeeLifecycleTransition,
) -> Result<Option<(Placed, Option<String>)>, HrError> {
    let Some(unit) = transition
        .to_org_unit_id
        .filter(|_| transition.event_type == "TRANSFER")
    else {
        return Ok(None);
    };
    let hire: Option<Option<String>> = sqlx::query_scalar(
        "SELECT hire_date FROM person_employees_current e WHERE e.org_id=$1 AND e.id=$2 \
         AND NOT EXISTS (SELECT 1 FROM employment_assignments a WHERE a.org_id=e.org_id \
           AND a.employee_id=e.id AND a.superseded_at IS NULL \
           AND (a.valid_to IS NULL OR a.valid_to > COALESCE(e.hire_on, '-infinity'::date)))",
    )
    .bind(org)
    .bind(employee)
    .fetch_optional(tx.as_mut())
    .await?;
    let Some(hire) = hire else { return Ok(None) };
    let at = unit_placement(tx.as_mut(), org, unit)
        .await
        .map_err(coded)?;
    Ok(at.map(|at| (at, hire)))
}

pub(super) async fn initial_placement(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    prepared: &PreparedLifecycleEvent,
    (at, hire): (Placed, Option<String>),
    from_hire: bool,
) -> Result<InitialPlacement, HrError> {
    let effective = parse_yyyy_mm_dd(&prepared.transition.effective_date)?;
    let from = if from_hire || prepared.change_mode == Some(ChangeMode::Setup) {
        let hire = hire
            .as_deref()
            .and_then(|date| parse_yyyy_mm_dd(date).ok())
            .unwrap_or(effective);
        initial_placement_start(tx.as_mut(), at.workplace_id, hire)
            .await
            .map_err(coded)?
    } else {
        effective
    };
    open_workplace_entity(tx.as_mut(), org, at.workplace_id, Some(from))
        .await
        .map_err(coded)?;
    if from < today_kst() {
        payroll_open_since(tx, org, Some(at.legal_entity_id), from, None).await?;
    }
    Ok(InitialPlacement {
        workplace: at.workplace_id,
        from,
    })
}

/// Takes back the first placement `event`, or the act it corrects, gave the person, with the company
/// name it brought. True when it did.
pub(super) async fn take_back_first_placement(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    event: Uuid,
) -> Result<bool, HrError> {
    let acts: Vec<(Uuid, Option<String>)> = sqlx::query_as(
        "WITH RECURSIVE act AS (SELECT id, voids_event_id, from_company FROM employee_lifecycle_events \
           WHERE org_id = $1 AND id = $2 \
         UNION SELECT l.id, l.voids_event_id, l.from_company FROM employee_lifecycle_events l \
           JOIN act ON l.org_id = $1 AND l.id = act.voids_event_id) SELECT id, from_company FROM act",
    )
    .bind(org)
    .bind(event)
    .fetch_all(tx.as_mut())
    .await?;
    let undecided = acts
        .iter()
        .any(|(_, from)| from.as_deref() == Some(ENTITY_UNDECIDED));
    let acts: Vec<Uuid> = acts.into_iter().map(|(id, _)| id).collect();
    let Some((entity, from, written)) = take_back_first_in_tx(tx.as_mut(), org, employee, &acts)
        .await
        .map_err(coded)?
    else {
        return Ok(false);
    };
    payroll_open_since(tx, org, entity, from, Some(written)).await?;
    if undecided {
        undecide_company(tx, org, employee, ENTITY_UNDECIDED).await?;
    }
    Ok(true)
}

/// A closed payroll keeps the people it paid: refuses while a month since `from` is closed for
/// everybody or for a pay group of the legal entity; for a placement on record, only one closed
/// after it was `written`. The advisory key orders this read with a lock being made.
async fn payroll_open_since(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    entity: Option<Uuid>,
    from: Date,
    written: Option<OffsetDateTime>,
) -> Result<(), HrError> {
    lock_period_lock_key(tx, PeriodLockDomain::Payroll, org).await?;
    let closed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM period_locks l WHERE l.org_id = $1 AND l.domain = 'payroll' \
           AND period_lock_effective(l) AND l.period_end >= $3 AND l.period_start <= $4 \
           AND ($5::timestamptz IS NULL OR l.locked_at >= $5) \
           AND (l.pay_group_id IS NULL OR l.pay_group_id IN ( \
             SELECT id FROM pay_groups WHERE org_id = $1 AND legal_entity_id = $2)))",
    )
    .bind(org)
    .bind(entity)
    .bind(from)
    .bind(today_kst())
    .bind(written)
    .fetch_one(tx.as_mut())
    .await?;
    if closed {
        return Err(HrError::from_kernel(
            KernelError::conflict("a payroll month since the placement's first day is closed")
                .with_code(match written {
                    Some(_) => "placement_in_closed_payroll",
                    None => PERIOD_LOCKED,
                }),
        ));
    }
    Ok(())
}

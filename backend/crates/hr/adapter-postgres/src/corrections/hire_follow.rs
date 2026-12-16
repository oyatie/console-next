// SPDX-License-Identifier: LicenseRef-Proprietary
//! What follows a corrected hire date in the same transaction. The opening lifecycle event keeps
//! the date that was entered (the ledger is append-only; readers present the corrected one through
//! `directory/employment_start.rs`); the hire case, a contract that started on the old date and
//! the employment's first placement move.

use http::StatusCode;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use console_platform_db::PeriodLockDomain;

use super::head::LockedEmployee;
use super::refusal;
use super::write::{FieldValue, value_of};
use crate::HrError;

/// Refuses a hire date that a pending hire or the contract cannot take.
pub(super) async fn check(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee_id: Uuid,
    head: &LockedEmployee,
    fields: &[FieldValue],
) -> Result<(), HrError> {
    let Some(Some(hire)) = value_of(fields, "hire_date") else {
        return Ok(());
    };
    // shortcut: a pending hire starts with its scheduled onboarding, which this path does not
    // move; moving it (cancel and schedule again) replaces this refusal.
    let started = time::Date::parse(hire, &time::format_description::well_known::Iso8601::DATE)
        .is_ok_and(|day| day <= crate::clock::today_kst());
    if head.employment_status == "PRE_HIRE" && started {
        return Err(refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "pre_hire_hire_date_needs_start",
            "a pending hire whose start date has come is started, not corrected",
        ));
    }
    let after_end: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employee_employment_profiles \
         WHERE org_id = $1 AND employee_id = $2 AND contract_end_date < entity_try_iso_date($3))",
    )
    .bind(org)
    .bind(employee_id)
    .bind(hire)
    .fetch_one(tx.as_mut())
    .await?;
    if after_end {
        return Err(refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "hire_date_after_contract_end",
            "hire_date must be on or before the contract end date",
        ));
    }
    // Moved back, the person gains days in months whose payroll may be closed; those runs keep the
    // roster they paid, so the days are paid by a correction payroll, never by rewriting the start.
    // With no readable hire date on record the employment started with its first placement (the
    // import's apply day). The same advisory key a period lock's creation takes orders the two.
    console_platform_db::lock_period_lock_key(tx, PeriodLockDomain::Payroll, org).await?;
    let closed: bool = sqlx::query_scalar(
        "WITH span AS (SELECT entity_try_iso_date($4) AS new_start, COALESCE(entity_try_iso_date($3), \
              (SELECT min(a.valid_from) FROM employment_assignments a \
                WHERE a.org_id = $1 AND a.employee_id = $2 AND a.superseded_at IS NULL), $5) AS old_start) \
         SELECT EXISTS (SELECT 1 FROM span, period_locks l \
          WHERE span.new_start < span.old_start AND l.domain = 'payroll' AND period_lock_effective(l) \
            AND l.period_start < span.old_start AND l.period_end >= span.new_start \
            AND (l.pay_group_id IS NULL OR l.pay_group_id IN ( \
                 SELECT g.id FROM pay_groups g JOIN employment_assignments a \
                   ON a.org_id = g.org_id AND a.legal_entity_id = g.legal_entity_id \
                  WHERE a.org_id = $1 AND a.employee_id = $2 AND a.superseded_at IS NULL \
                    AND (NOT EXISTS (SELECT 1 FROM pay_groups other WHERE other.org_id = g.org_id \
                                      AND other.legal_entity_id = g.legal_entity_id AND other.id <> g.id) \
                         OR EXISTS (SELECT 1 FROM employee_pay_group_assignments p WHERE p.org_id = g.org_id \
                                     AND p.employee_id = a.employee_id AND p.pay_group_id = g.id \
                                     AND p.superseded_at IS NULL)))))",
    )
    .bind(org)
    .bind(employee_id)
    .bind(head.hire_date.as_deref())
    .bind(hire)
    .bind(crate::clock::today_kst())
    .fetch_one(tx.as_mut())
    .await?;
    if closed {
        return Err(refusal(
            StatusCode::UNPROCESSABLE_ENTITY,
            "hire_date_payroll_closed",
            "the earlier hire date falls in a closed payroll month; pay those days with a correction payroll",
        ));
    }
    Ok(())
}

/// Moves the current employment's hire case, a contract that started on the old hire date and
/// the first placement to the new one. Open case items take their due dates from the case date
/// when next read.
pub(super) async fn follow_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    employee_id: Uuid,
    actor: Uuid,
    head: &LockedEmployee,
    fields: &[FieldValue],
) -> Result<(), HrError> {
    let Some(Some(new)) = value_of(fields, "hire_date") else {
        return Ok(());
    };
    let day = |d: &str| time::Date::parse(d, &time::format_description::well_known::Iso8601::DATE);
    // An unreadable stored date names no placement to move; an absent one is the import's apply day.
    if let (Ok(to), Ok(from)) = (day(new), head.hire_date.as_deref().map(day).transpose()) {
        console_entity_adapter_postgres::employment_hire_date::follow_hire_date_in_tx(
            tx.as_mut(),
            org,
            employee_id,
            actor,
            from,
            to,
        )
        .await
        .map_err(crate::lifecycle::title_reason::coded)?;
    }
    sqlx::query(concat!(
        "UPDATE lifecycle_cases c SET effective_date = entity_try_iso_date($3), version = c.version + 1 \
         FROM employee_lifecycle_events l \
         WHERE c.org_id = $1 AND c.employee_id = $2 AND c.kind = 'HIRE' AND c.state <> 'CANCELLED' \
           AND c.effective_date <> entity_try_iso_date($3) AND l.org_id = c.org_id AND l.id = c.trigger_id AND",
        crate::current_opening_event!("l")
    ))
    .bind(org)
    .bind(employee_id)
    .bind(new)
    .execute(tx.as_mut())
    .await?;
    sqlx::query(
        "UPDATE employee_employment_profiles SET contract_start_date = entity_try_iso_date($4) \
         WHERE org_id = $1 AND employee_id = $2 AND contract_start_date = entity_try_iso_date($3)",
    )
    .bind(org)
    .bind(employee_id)
    .bind(head.hire_date.as_deref())
    .bind(new)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

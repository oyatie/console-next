//! EMP-MODEL person facts on the legacy `employees` head (parity E3, E4):
//! date of birth, work email and ID document type. `employees` belongs to
//! `ObjectKey::Employment`, so its DML lives in this crate; the HR adapter
//! validates and authorizes, then calls this inside its own transaction.

use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

/// The three person facts as they will be stored (already validated).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EmployeePersonFacts<'a> {
    pub birth_date: Option<Date>,
    pub work_email: Option<&'a str>,
    pub id_type: Option<&'a str>,
}

/// Writes the person facts and bumps `updated_at`, in the caller's
/// transaction (which holds the row lock).
///
/// # Errors
/// The driver error verbatim (a CHECK refusal surfaces as 23514).
pub async fn set_employee_person_facts(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    employee_id: Uuid,
    facts: EmployeePersonFacts<'_>,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE employees SET birth_date = $3, work_email = $4, id_type = $5, updated_at = now() \
         WHERE org_id = $1 AND id = $2",
    )
    .bind(org_id)
    .bind(employee_id)
    .bind(facts.birth_date)
    .bind(facts.work_email)
    .bind(facts.id_type)
    .execute(tx.as_mut())
    .await
    .map(|_| ())
}

/// Moves `updated_at`, the version every save is judged by, after a write to
/// the person's facts outside `employees` (their profile, personal facts or
/// register). Without it a save prepared before that write goes over it. A
/// ledger row of the same transaction carries the same time.
///
/// # Errors
/// The driver error verbatim.
pub async fn touch_employees(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    employee_ids: &[Uuid],
) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE employees SET updated_at = now() WHERE org_id = $1 AND id = ANY($2)")
        .bind(org_id)
        .bind(employee_ids)
        .execute(tx.as_mut())
        .await
        .map(|_| ())
}

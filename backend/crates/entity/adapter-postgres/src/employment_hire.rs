//! A person's first legal entity · workplace assignment, written inside the
//! caller's own transaction (registration MR-22, import MR-7; ADR-004: this
//! crate stays the one writer of `employment_assignments`).
//!
//! - [`unit_placement`] finds the legal entity · workplace an org unit sits
//!   in: its own open placement, else its nearest ancestor's (a department or
//!   team under the workplace's SITE unit).
//! - [`unit_contradicts`] names the workplace a placement would contradict.
//! - [`open_workplaces`] names every open workplace, for an import's
//!   workplace column.
//! - [`hire_in_tx`] writes the first assignment from the hire date, once;
//!   [`hire_all_in_tx`] writes many in one statement.
//! - [`take_back_first_in_tx`] supersedes the one a taken-back act of hr wrote.
//! - [`withdraw_in_tx`] supersedes every live one of a voided record, or of a person whose
//!   first place an import rollback takes back.
//!
//! The caller holds the employee row (it has just inserted it), which
//! serialises writers; the no-overlap trigger is the backstop.

use console_kernel_core::KernelError;
use sqlx::PgConnection;
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::employment_moves::{MoveWrite, later_refusal, open_workplace_entity};
use crate::employment_rows::supersede;

/// Where a person is placed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placed {
    pub legal_entity_id: Uuid,
    pub workplace_id: Uuid,
}

fn internal(error: sqlx::Error) -> KernelError {
    KernelError::internal(format!("employment assignment write failed: {error}"))
}

/// The legal entity · workplace of `unit` today: the open placement of the
/// unit or of its nearest ancestor that has one. `None` when no ancestor is
/// placed. The one resolver (0319 `placement_unit_workplaces`): registration,
/// binding, reassignment and the placement checks all judge a unit through it.
///
/// # Errors
/// Internal on a database fault.
pub async fn unit_placement(
    conn: &mut PgConnection,
    org: Uuid,
    unit: Uuid,
) -> Result<Option<Placed>, KernelError> {
    // the resolver reads every unit head of the tenant; scope it to
    // the chain if a tenant's org tree grows past a few thousand units.
    let found: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT legal_entity_id, workplace_id FROM placement_unit_workplaces($1, $2)",
    )
    .bind(org)
    .bind(unit)
    .fetch_optional(&mut *conn)
    .await
    .map_err(internal)?;
    Ok(found.map(|(legal_entity_id, workplace_id)| Placed {
        legal_entity_id,
        workplace_id,
    }))
}

/// The workplace the employee's department sits in today when it is not
/// `workplace`: placing them there would contradict the org chart (org-01).
/// `None` when they agree, or the employee is in no placed department.
///
/// # Errors
/// Internal on a database fault.
pub async fn unit_contradicts(
    conn: &mut PgConnection,
    org: Uuid,
    employee: Uuid,
    workplace: Uuid,
) -> Result<Option<Uuid>, KernelError> {
    let unit: Option<Option<Uuid>> =
        sqlx::query_scalar("SELECT org_unit_id FROM employees WHERE org_id = $1 AND id = $2")
            .bind(org)
            .bind(employee)
            .fetch_optional(&mut *conn)
            .await
            .map_err(internal)?;
    let Some(unit) = unit.flatten() else {
        return Ok(None);
    };
    Ok(unit_placement(conn, org, unit)
        .await?
        .map(|p| p.workplace_id)
        .filter(|at| *at != workplace))
}

/// Every open workplace (neither it nor its legal entity closed or voided)
/// with its current name, for matching a workplace column of an import (MR-7).
///
/// # Errors
/// Internal on a database fault.
pub async fn open_workplaces(
    conn: &mut PgConnection,
    org: Uuid,
) -> Result<Vec<(String, Uuid)>, KernelError> {
    sqlx::query_as(
        "SELECT r.name, w.id FROM workplaces w \
         JOIN legal_entities e ON e.org_id = w.org_id AND e.id = w.legal_entity_id \
         JOIN LATERAL (SELECT name FROM workplace_revisions x WHERE x.org_id = w.org_id \
           AND x.workplace_id = w.id ORDER BY x.effective_from DESC, x.version DESC LIMIT 1) r ON true \
         WHERE w.org_id = $1 AND w.voided_at IS NULL AND w.closed_on IS NULL \
           AND e.voided_at IS NULL AND e.closed_on IS NULL",
    )
    .bind(org)
    .fetch_all(&mut *conn)
    .await
    .map_err(internal)
}

/// Initial placement starts at hire or the foundation objects' opening, whichever is later; during
/// setup only an opening a person entered counts (`entity_workplace_admits_from`).
///
/// # Errors
/// Internal on a database fault.
pub async fn initial_placement_start(
    conn: &mut PgConnection,
    workplace: Uuid,
    hire: Date,
) -> Result<Date, KernelError> {
    let opened: Option<Date> = sqlx::query_scalar("SELECT entity_workplace_admits_from($1)")
        .bind(workplace)
        .fetch_one(conn)
        .await
        .map_err(internal)?;
    Ok(opened.map_or(hire, |opened| hire.max(opened)))
}

/// Place the person at the open workplace `workplace` from `from`, open-ended.
/// The cause is `SETUP_BIND` while the tenant is in SETUP, `HIRE` after.
///
/// # Errors
/// 422 `workplace_not_open`; 409 `employee_already_placed` when the person
/// already has an assignment; internal on a database fault.
pub async fn hire_in_tx(
    conn: &mut PgConnection,
    w: MoveWrite,
    workplace: Uuid,
    from: Date,
) -> Result<Placed, KernelError> {
    let entity = open_workplace_entity(conn, w.org_id, workplace, Some(from)).await?;
    let placed: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM employment_assignments \
         WHERE org_id = $1 AND employee_id = $2 AND superseded_at IS NULL \
           AND (valid_to IS NULL OR valid_to > $3))",
    )
    .bind(w.org_id)
    .bind(w.employee_id)
    .bind(from)
    .fetch_one(&mut *conn)
    .await
    .map_err(internal)?;
    if placed {
        return Err(
            KernelError::conflict("the employee already has a 법인 · 사업장 assignment")
                .with_code("employee_already_placed"),
        );
    }
    insert_from(conn, w, entity, workplace, from).await
}

/// One open-ended assignment from `from` (`SETUP_BIND` in SETUP, `HIRE` after).
pub(crate) async fn insert_from(
    conn: &mut PgConnection,
    w: MoveWrite,
    entity: Uuid,
    workplace: Uuid,
    from: Date,
) -> Result<Placed, KernelError> {
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
           valid_from, cause, actor_id, command_id) \
         SELECT $1, $2, $3, $4, $5, \
           CASE WHEN EXISTS (SELECT 1 FROM tenant_phase WHERE org_id = $1 AND phase = 'SETUP') \
                THEN 'SETUP_BIND' ELSE 'HIRE' END, $6, $7",
    )
    .bind(w.org_id)
    .bind(w.employee_id)
    .bind(entity)
    .bind(workplace)
    .bind(from)
    .bind(w.actor_id)
    .bind(w.command_id)
    .execute(&mut *conn)
    .await
    .map_err(internal)?;
    Ok(Placed {
        legal_entity_id: entity,
        workplace_id: workplace,
    })
}

/// [`hire_in_tx`] for many `(employee, workplace, hire date)` in one statement,
/// each from the hire date or the workplace's opening, whichever is later, where
/// during setup only an opening a person entered counts (`entity_workplace_admits_from`):
/// `(employee, assignment)` for each placed. A person already placed, or whose
/// workplace or legal entity is not open, is left out.
///
/// # Errors
/// Internal on a database fault.
pub async fn hire_all_in_tx(
    conn: &mut PgConnection,
    org: Uuid,
    actor: Uuid,
    people: &[(Uuid, Uuid, Date)],
) -> Result<Vec<(Uuid, Uuid)>, KernelError> {
    if people.is_empty() {
        return Ok(Vec::new());
    }
    let employees: Vec<Uuid> = people.iter().map(|p| p.0).collect();
    let workplaces: Vec<Uuid> = people.iter().map(|p| p.1).collect();
    let hires: Vec<Date> = people.iter().map(|p| p.2).collect();
    sqlx::query_as(
        "WITH input AS (SELECT * FROM unnest($3::uuid[], $4::uuid[], $5::date[]) i(employee, workplace, hire)), \
         open AS (SELECT w.id, w.legal_entity_id, entity_workplace_admits_from(w.id) AS opened \
           FROM workplaces w JOIN legal_entities e ON e.org_id = w.org_id AND e.id = w.legal_entity_id \
           WHERE w.org_id = $1 AND w.id IN (SELECT workplace FROM input) AND w.voided_at IS NULL \
             AND w.closed_on IS NULL AND e.voided_at IS NULL AND e.closed_on IS NULL) \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
           valid_from, cause, actor_id, command_id) \
         SELECT $1, i.employee, o.legal_entity_id, i.workplace, GREATEST(i.hire, o.opened), \
           CASE WHEN EXISTS (SELECT 1 FROM tenant_phase WHERE org_id = $1 AND phase = 'SETUP') \
                THEN 'SETUP_BIND' ELSE 'HIRE' END, $2, gen_random_uuid() \
         FROM input i JOIN open o ON o.id = i.workplace \
         WHERE NOT EXISTS (SELECT 1 FROM employment_assignments a WHERE a.org_id = $1 \
           AND a.employee_id = i.employee AND a.superseded_at IS NULL) \
         RETURNING employee_id, id",
    )
    .bind(org)
    .bind(actor)
    .bind(employees)
    .bind(workplaces)
    .bind(hires)
    .fetch_all(&mut *conn)
    .await
    .map_err(internal)
}

/// A placement taken back: its legal entity, its first day, when the act first wrote it.
pub type TakenBack = (Option<Uuid>, Date, OffsetDateTime);

/// Takes back the first placement that one of `acts` wrote (an act of hr and those it corrects),
/// also when its row was copied since (a corrected hire date, a move taken back): the person is at
/// no legal entity · workplace again. Returns the legal entity, the day it started and when it was
/// written; `None` when the acts placed nobody, or the placement was corrected since.
///
/// # Errors
/// 409 `assignment_after_move` when a later placement follows it; internal on a database fault.
pub async fn take_back_first_in_tx(
    conn: &mut PgConnection,
    org: Uuid,
    employee: Uuid,
    acts: &[Uuid],
) -> Result<Option<TakenBack>, KernelError> {
    let live: Vec<(Uuid, Option<Uuid>, Date, OffsetDateTime, bool)> = sqlx::query_as(
        "SELECT a.id, a.legal_entity_id, a.valid_from, \
           (SELECT min(f.created_at) FROM employment_assignments f WHERE f.org_id = a.org_id \
              AND f.employee_id = a.employee_id AND f.command_id = ANY($3) \
              AND f.cause IN ('HIRE', 'SETUP_BIND')), \
           a.cause IN ('HIRE', 'SETUP_BIND') \
         FROM employment_assignments a \
         WHERE a.org_id = $1 AND a.employee_id = $2 AND a.superseded_at IS NULL AND EXISTS ( \
           SELECT 1 FROM employment_assignments f WHERE f.org_id = a.org_id \
             AND f.employee_id = a.employee_id AND f.command_id = ANY($3) \
             AND f.cause IN ('HIRE', 'SETUP_BIND') \
             AND (a.valid_to IS NULL OR a.valid_to > f.valid_from)) FOR UPDATE",
    )
    .bind(org)
    .bind(employee)
    .bind(acts)
    .fetch_all(&mut *conn)
    .await
    .map_err(internal)?;
    match live[..] {
        [(id, entity, from, written, true)] => {
            supersede(conn, org, id).await?;
            Ok(Some((entity, from, written)))
        }
        [] | [_] => Ok(None),
        _ => Err(later_refusal()),
    }
}

/// A voided registration (MR-26), or a first place an import rollback takes back,
/// never held its legal entity · workplace: every live assignment of the `people` is
/// superseded, so no headcount, roster or "people still placed here" check counts it.
/// Returns how many.
///
/// # Errors
/// Internal on a database fault.
pub async fn withdraw_in_tx(
    conn: &mut PgConnection,
    org: Uuid,
    people: &[Uuid],
) -> Result<u64, KernelError> {
    sqlx::query(
        "UPDATE employment_assignments SET superseded_at = now() \
         WHERE org_id = $1 AND employee_id = ANY($2) AND superseded_at IS NULL",
    )
    .bind(org)
    .bind(people)
    .execute(&mut *conn)
    .await
    .map(|done| done.rows_affected())
    .map_err(internal)
}

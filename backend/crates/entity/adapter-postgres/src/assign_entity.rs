// SPDX-License-Identifier: LicenseRef-Proprietary
//! The go-live legal-entity blocker's one-call fix, during setup only: everyone it counts
//! (employed today, no legal entity) placed where their department is, else at the chosen one.

use console_entity_application::{Actor, AssignEntity};
use console_entity_domain::Refusal;
use console_kernel_core::{ChangeMode, TenantPhase, WriteClass};
use console_platform_db::{with_audits, with_org_conn};
use serde_json::json;
use uuid::Uuid;

use crate::assignment::check_pair;
use crate::command::{Outcome, claim, command_id, finish};
use crate::{PgEntityError, PgEntityStore, admit, audit, read_phase};

/// The people the click places (`fresh`), one predicate for the apply and for the count the button
/// shows, so the button never promises anyone the apply would leave. Of the people the go-live
/// blocker counts (employed today, no legal entity resolved), each goes to their department's legal
/// entity (its nearest placement naming one) at the department's workplace there, else that legal
/// entity's only open one, never a guess between several; someone whose department names none goes
/// to the chosen legal entity `$2` at `$3`. A row starts at the hire date (today when unknown), never
/// before an opening a person entered, and only where no live assignment is still open then. `$lock` locks
/// the people for the apply.
macro_rules! placeable {
    ($lock:literal) => {
        concat!("WITH RECURSIVE heads AS (SELECT DISTINCT ON (r.org_unit_id) r.org_unit_id AS id, \
         NULLIF(r.attributes ->> 'parent_id', '')::uuid AS parent \
       FROM org_unit_revisions r WHERE r.org_id = $1 ORDER BY r.org_unit_id, r.version DESC), \
     people AS (SELECT e.id, e.hire_on, e.org_unit_id FROM employees e \
       WHERE e.org_id = $1 AND e.merged_into_employee_id IS NULL \
         AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) \
         AND NOT EXISTS (SELECT 1 FROM employment_resolved_assignments r \
           WHERE r.org_id = e.org_id AND r.employee_id = e.id AND r.legal_entity_id IS NOT NULL) \
       ", $lock, "), \
     up AS (SELECT h.id AS unit, h.id AS at, h.parent, 0 AS depth FROM heads h \
         WHERE h.id IN (SELECT org_unit_id FROM people) \
       UNION ALL SELECT up.unit, h.id, h.parent, up.depth + 1 FROM up JOIN heads h ON h.id = up.parent \
         WHERE up.depth < 32), \
     owner AS (SELECT DISTINCT ON (up.unit) up.unit, p.legal_entity_id AS entity FROM up \
       JOIN org_unit_placements p ON p.org_id = $1 AND p.org_unit_id = up.at \
         AND p.valid_to IS NULL AND p.legal_entity_id IS NOT NULL \
       ORDER BY up.unit, up.depth), \
     units AS (SELECT o.unit, o.entity, COALESCE( \
         (SELECT u.workplace_id FROM placement_unit_workplaces($1, o.unit) u \
           WHERE u.legal_entity_id = o.entity), \
         (SELECT (array_agg(w.id))[1] FROM workplaces w WHERE w.org_id = $1 \
           AND w.legal_entity_id = o.entity AND w.voided_at IS NULL AND w.closed_on IS NULL \
           HAVING count(*) = 1)) AS workplace FROM owner o), \
     aimed AS (SELECT p.id, p.hire_on, COALESCE(u.entity, $2) AS entity, \
         CASE WHEN u.entity IS NULL THEN $3 ELSE u.workplace END AS workplace \
       FROM people p LEFT JOIN units u ON u.unit = p.org_unit_id), \
     dated AS (SELECT a.id, a.entity, a.workplace, GREATEST(COALESCE(a.hire_on, entity_today()), \
         entity_workplace_admits_from(a.workplace)) AS start \
       FROM aimed a JOIN workplaces w ON w.org_id = $1 AND w.id = a.workplace \
       JOIN legal_entities l ON l.org_id = $1 AND l.id = w.legal_entity_id \
       WHERE w.legal_entity_id = a.entity AND w.voided_at IS NULL AND w.closed_on IS NULL \
         AND l.voided_at IS NULL AND l.closed_on IS NULL), \
     fresh AS (SELECT d.* FROM dated d WHERE NOT EXISTS (SELECT 1 FROM employment_assignments x \
       WHERE x.org_id = $1 AND x.employee_id = d.id AND x.superseded_at IS NULL \
       AND (x.valid_to IS NULL OR x.valid_to > d.start))) ")
    };
}
const PLACE: &str = concat!(
    placeable!("FOR UPDATE OF e"),
    "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
       valid_from, cause, actor_id, command_id) \
     SELECT $1, f.id, f.entity, f.workplace, f.start, 'SETUP_BIND', $4, $5 FROM fresh f \
     RETURNING employee_id, legal_entity_id"
);
const PLACEABLE: &str = concat!(placeable!(""), "SELECT count(*) FROM fresh");

impl PgEntityStore {
    /// During setup, place everyone the go-live blocker counts, each from their own hire date, in
    /// one write: at their department's legal entity and workplace ([`PLACE`]); someone whose
    /// department names no legal entity at the chosen one's primary workplace, unless one is named.
    /// Returns how many; the audit names them and who went by their department.
    ///
    /// # Errors
    /// Field issues, `setup_only` after go-live, or database faults.
    pub async fn assign_entity(
        &self,
        actor: &Actor,
        cmd: AssignEntity,
    ) -> Result<i64, PgEntityError> {
        let actor = actor.clone();
        with_audits(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                if let Some(done) = claim(tx, &actor, "employment_assignment.assign_entity", serde_json::to_value(&cmd)?).await? {
                    return Ok((done.count.unwrap_or_default(), vec![]));
                }
                let admitted = admit(tx, WriteClass::EntityStructure).await?;
                if admitted.mode != ChangeMode::Setup {
                    return Err(Refusal::conflict("setup_only", "after go-live a person is placed by a hire or a transfer").into());
                }
                let Some(entity) = cmd.legal_entity_id else {
                    return Err(Refusal::field("legal_entity_id", "required").into());
                };
                let fallback = match cmd.workplace_id {
                    Some(workplace) => { check_pair(tx, entity, workplace).await?; Some(workplace) }
                    None => primary_workplace(tx, entity).await?,
                };
                // With no open workplace there the click still places whom their department decides.
                if fallback.is_none() && !open_entity(tx, entity).await? {
                    return Err(Refusal::field("legal_entity_id", "not_found").into());
                }
                let mut placed: Vec<(Uuid, Uuid)> = sqlx::query_as(PLACE)
                    .bind(*actor.org.as_uuid())
                    .bind(entity)
                    .bind(fallback)
                    .bind(*actor.user.as_uuid())
                    .bind(command_id(&actor)?)
                    .fetch_all(tx.as_mut())
                    .await?;
                placed.sort_unstable();
                let count = i64::try_from(placed.len()).unwrap_or(i64::MAX);
                // Who went to their own department's legal entity rather than the chosen one.
                let by_department: Vec<_> = placed.iter().filter(|(_, at)| *at != entity)
                    .map(|(id, at)| json!({"employee_id": id, "legal_entity_id": at})).collect();
                let employees: Vec<Uuid> = placed.iter().map(|(id, _)| *id).collect();
                let event = audit(&actor, "employment_assignment.assign_entity", "legal_entity", entity, admitted, json!({
                    "workplace_id": fallback, "employees": employees, "by_department": by_department,
                }))?;
                finish(tx, &actor, &Outcome { target: Some(entity), change_mode: Some(admitted.mode.as_str().into()), count: Some(count) }).await?;
                Ok((count, vec![event]))
            })
        })
        .await
    }
}

impl PgEntityStore {
    /// How many the one-click assign would place now with `legal_entity_id` chosen (none chosen:
    /// only the people their department places): the same predicate as the apply, without a lock.
    ///
    /// # Errors
    /// Database faults.
    pub async fn assign_entity_count(
        &self,
        actor: &Actor,
        legal_entity_id: Option<Uuid>,
    ) -> Result<i64, PgEntityError> {
        let org = *actor.org.as_uuid();
        with_org_conn(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                if read_phase(tx, false).await? != TenantPhase::Setup {
                    return Ok(0);
                }
                let fallback = match legal_entity_id {
                    Some(entity) => primary_workplace(tx, entity).await?,
                    None => None,
                };
                let count: i64 = sqlx::query_scalar(PLACEABLE)
                    .bind(org)
                    .bind(legal_entity_id)
                    .bind(fallback)
                    .fetch_one(tx.as_mut())
                    .await?;
                Ok(count)
            })
        })
        .await
    }
}

/// Whether `entity` is an open legal entity of the tenant.
async fn open_entity(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    entity: Uuid,
) -> Result<bool, PgEntityError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM legal_entities \
           WHERE id = $1 AND voided_at IS NULL AND closed_on IS NULL)",
    )
    .bind(entity)
    .fetch_one(tx.as_mut())
    .await?)
}

/// The open legal entity `entity`'s primary workplace: its primary, else its head office, else its first.
async fn primary_workplace(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    entity: Uuid,
) -> Result<Option<Uuid>, PgEntityError> {
    Ok(sqlx::query_scalar(
        "SELECT w.id FROM workplaces w JOIN legal_entities e ON e.id = w.legal_entity_id \
         WHERE w.legal_entity_id = $1 AND w.voided_at IS NULL AND w.closed_on IS NULL \
           AND e.voided_at IS NULL AND e.closed_on IS NULL \
         ORDER BY COALESCE(w.id = e.primary_workplace_id, false) DESC, \
           COALESCE(w.id = e.head_office_workplace_id, false) DESC, w.sort_order NULLS LAST, w.created_at, w.id \
         LIMIT 1",
    )
    .bind(entity)
    .fetch_optional(tx.as_mut())
    .await?)
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! The go-live legal-entity blocker's one-call fix, during setup only: everyone it counts
//! (employed today, no legal entity) placed at one legal entity, each where their department is.

use console_entity_application::{Actor, AssignEntity};
use console_entity_domain::Refusal;
use console_kernel_core::{ChangeMode, WriteClass};
use console_platform_db::with_audits;
use serde_json::json;
use uuid::Uuid;

use crate::assignment::check_pair;
use crate::command::{Outcome, claim, command_id, finish};
use crate::{PgEntityError, PgEntityStore, admit, audit};

/// The people the go-live blocker counts (employed today, no legal entity resolved), each at the
/// workplace of their department's placement when it is in legal entity `$2`, else at `$3`; a
/// department placed in another legal entity leaves the person alone. Each row starts at their
/// hire date (today when unknown), never before the workplace opens, and only where no live
/// assignment is still open then. One row per person, stamped with the click's command id `$5`.
const PLACE: &str = "WITH units AS (SELECT org_unit_id, legal_entity_id, workplace_id \
       FROM placement_unit_workplaces($1)), \
     people AS (SELECT e.id, e.hire_on, e.org_unit_id FROM employees e \
       WHERE e.org_id = $1 AND e.merged_into_employee_id IS NULL \
         AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) \
         AND NOT EXISTS (SELECT 1 FROM employment_resolved_assignments r \
           WHERE r.org_id = e.org_id AND r.employee_id = e.id AND r.legal_entity_id IS NOT NULL) \
       FOR UPDATE OF e), \
     aimed AS (SELECT p.id, p.hire_on, CASE WHEN u.legal_entity_id IS NULL THEN $3 \
         WHEN u.legal_entity_id = $2 THEN u.workplace_id END AS workplace \
       FROM people p LEFT JOIN units u ON u.org_unit_id = p.org_unit_id), \
     dated AS (SELECT a.id, a.workplace, GREATEST(COALESCE(a.hire_on, entity_today()), \
         entity_workplace_opens_on(a.workplace)) AS start \
       FROM aimed a JOIN workplaces w ON w.org_id = $1 AND w.id = a.workplace \
       WHERE w.legal_entity_id = $2 AND w.voided_at IS NULL AND w.closed_on IS NULL) \
     INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
       valid_from, cause, actor_id, command_id) \
     SELECT $1, d.id, $2, d.workplace, d.start, 'SETUP_BIND', $4, $5 FROM dated d \
     WHERE NOT EXISTS (SELECT 1 FROM employment_assignments x WHERE x.org_id = $1 \
       AND x.employee_id = d.id AND x.superseded_at IS NULL \
       AND (x.valid_to IS NULL OR x.valid_to > d.start)) \
     RETURNING employee_id";

impl PgEntityStore {
    /// During setup, place everyone the go-live blocker counts at one legal entity (at their
    /// department's workplace in it, else its primary workplace unless one is named), each from
    /// their own hire date, in one write. Returns how many; the audit names them.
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
                    None => sqlx::query_scalar(
                        "SELECT w.id FROM workplaces w JOIN legal_entities e ON e.id = w.legal_entity_id \
                         WHERE w.legal_entity_id = $1 AND w.voided_at IS NULL AND w.closed_on IS NULL \
                           AND e.voided_at IS NULL AND e.closed_on IS NULL \
                         ORDER BY COALESCE(w.id = e.primary_workplace_id, false) DESC, \
                           COALESCE(w.id = e.head_office_workplace_id, false) DESC, w.sort_order NULLS LAST, w.created_at, w.id \
                         LIMIT 1",
                    )
                    .bind(entity)
                    .fetch_optional(tx.as_mut())
                    .await?,
                };
                let Some(fallback) = fallback else {
                    return Err(Refusal::field("legal_entity_id", "not_found").into());
                };
                let mut placed: Vec<Uuid> = sqlx::query_scalar(PLACE)
                    .bind(*actor.org.as_uuid())
                    .bind(entity)
                    .bind(fallback)
                    .bind(*actor.user.as_uuid())
                    .bind(command_id(&actor)?)
                    .fetch_all(tx.as_mut())
                    .await?;
                placed.sort_unstable();
                let count = i64::try_from(placed.len()).unwrap_or(i64::MAX);
                let event = audit(&actor, "employment_assignment.assign_entity", "legal_entity", entity, admitted, json!({
                    "workplace_id": fallback, "employees": placed,
                }))?;
                finish(tx, &actor, &Outcome { target: Some(entity), change_mode: Some(admitted.mode.as_str().into()), count: Some(count) }).await?;
                Ok((count, vec![event]))
            })
        })
        .await
    }
}

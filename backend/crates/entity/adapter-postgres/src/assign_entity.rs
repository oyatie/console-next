// SPDX-License-Identifier: LicenseRef-Proprietary
//! The go-live legal-entity blocker's one-call fix: everyone current with no assignment placed at
//! one legal entity, each from their own hire date.

use console_entity_application::{Actor, AssignEntity};
use console_entity_domain::Refusal;
use console_kernel_core::WriteClass;
use console_platform_db::with_audits;
use serde_json::json;
use uuid::Uuid;

use crate::assignment::check_pair;
use crate::command::{Outcome, claim, finish};
use crate::{PgEntityError, PgEntityStore, admit, audit};

impl PgEntityStore {
    /// Place everyone current with no assignment at one legal entity (its primary workplace
    /// unless one is named), each from their own hire date, in one write. Returns how many.
    ///
    /// # Errors
    /// Field issues or database faults.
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
                let mut is = console_entity_domain::Issues::default();
                if cmd.legal_entity_id.is_none() { is.push("legal_entity_id", "required"); }
                let entity = is.finish_opt(|| cmd.legal_entity_id)?;
                let workplace = match cmd.workplace_id {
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
                let Some(workplace) = workplace else {
                    return Err(Refusal::field("workplace_id", "required").into());
                };
                let people: Vec<(Uuid, time::Date)> = sqlx::query_as(
                    "SELECT e.id, COALESCE(e.hire_on, entity_today()) FROM employees e \
                     WHERE e.merged_into_employee_id IS NULL \
                       AND entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) NOT IN ('EXITED', 'VOIDED') \
                       AND NOT EXISTS (SELECT 1 FROM employment_assignments a \
                         WHERE a.org_id = e.org_id AND a.employee_id = e.id AND a.superseded_at IS NULL) \
                     ORDER BY e.id FOR UPDATE OF e",
                )
                .fetch_all(tx.as_mut())
                .await?;
                let hires: Vec<(Uuid, Uuid, time::Date)> = people.into_iter().map(|(id, hire)| (id, workplace, hire)).collect();
                let placed = crate::employment_hire::hire_all_in_tx(tx.as_mut(), *actor.org.as_uuid(), *actor.user.as_uuid(), &hires).await?;
                let count = i64::try_from(placed.len()).unwrap_or(i64::MAX);
                let event = audit(&actor, "employment_assignment.assign_entity", "legal_entity", entity, admitted, json!({
                    "workplace_id": workplace, "employees": count,
                }))?;
                finish(tx, &actor, &Outcome { target: Some(entity), change_mode: Some(admitted.mode.as_str().into()), count: Some(count) }).await?;
                Ok((count, vec![event]))
            })
        })
        .await
    }
}

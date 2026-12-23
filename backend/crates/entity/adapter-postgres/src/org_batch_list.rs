// SPDX-License-Identifier: LicenseRef-Proprietary
//! The department batch list behind "setup phase records".

use console_entity_application::{Actor, OrgSetupBatchView};
use console_kernel_core::TenantPhase;
use console_platform_db::with_org_conn;
use sqlx::Row;
use uuid::Uuid;

use crate::org_batch::Step;
use crate::undo_order::waits;
use crate::{PgEntityError, PgEntityStore, read_phase};

impl PgEntityStore {
    /// The tenant's recent setup department batches, newest first.
    ///
    /// the latest 200; page by `created_at` if a setup ever runs
    /// more batches than a screen can list.
    ///
    /// # Errors
    /// Database faults.
    pub async fn list_org_setup_batches(
        &self,
        actor: &Actor,
    ) -> Result<Vec<OrgSetupBatchView>, PgEntityError> {
        let (org, granted) = (actor.org, actor.scope.granted().map(<[Uuid]>::to_vec));
        with_org_conn(&self.pool, org, |tx| {
            Box::pin(async move {
                let setup = read_phase(tx, false).await? == TenantPhase::Setup;
                let rows = sqlx::query(
                    "SELECT b.id, b.kind, b.undoes, b.undone_by, b.steps, b.actor_id, b.created_at, u.display_name AS actor_name, \
                       c.outcome->>'change_mode' AS change_mode, \
                       ARRAY(SELECT DISTINCT a.action FROM audit_events a WHERE a.org_id = b.org_id AND a.target_type = 'org_unit' \
                         AND a.target_id IN (SELECT s->>'org_unit_id' FROM jsonb_array_elements(b.steps) s) \
                         AND a.after_snap->>'batch_id' = b.id::text ORDER BY 1) AS actions, \
                       ARRAY(SELECT name FROM (SELECT DISTINCT ON (r.org_unit_id) r.attributes->>'name' AS name, s.position \
                         FROM jsonb_array_elements(b.steps) WITH ORDINALITY s(value, position) JOIN org_unit_revisions r \
                           ON r.org_unit_id = (s.value->>'org_unit_id')::uuid AND r.version = (s.value->>'after_version')::bigint \
                         ORDER BY r.org_unit_id, s.position DESC) names ORDER BY names.position) AS unit_names \
                     FROM org_setup_batches b LEFT JOIN person_accounts_current u ON u.id = b.actor_id \
                     LEFT JOIN entity_commands c ON c.command_id = b.command_id \
                     ORDER BY b.created_at DESC, b.id LIMIT 200",
                )
                .fetch_all(tx.as_mut())
                .await?;
                let mut out = Vec::with_capacity(rows.len());
                for r in rows {
                    let kind: String = r.try_get("kind")?;
                    let undone_by: Option<Uuid> = r.try_get("undone_by")?;
                    let steps: Vec<Step> = serde_json::from_value(r.try_get("steps")?)?;
                    out.push(OrgSetupBatchView {
                        id: r.try_get("id")?,
                        undoable: setup && kind == "APPLY" && undone_by.is_none(),
                        kind,
                        undoes: r.try_get("undoes")?,
                        undone_by,
                        undo_blocked_by: None,
                        undo_first: None,
                        units: steps.iter().map(Step::unit).collect(),
                        actor_id: r.try_get("actor_id")?,
                        actor_name: if granted.is_none() { r.try_get("actor_name")? } else { None },
                        actions: Some(r.try_get("actions")?),
                        unit_names: Some(r.try_get("unit_names")?),
                        change_mode: r.try_get("change_mode")?,
                        created_at: r.try_get("created_at")?,
                    });
                }
                let live: Vec<Uuid> = out.iter().filter(|b| b.undoable).map(|b| b.id).collect();
                let mut waits = waits(tx, org, granted.as_deref(), &live).await?;
                for batch in &mut out {
                    if let Some(wait) = waits.remove(&batch.id) {
                        batch.undo_blocked_by = Some(wait.reason.into());
                        batch.undo_first = wait.undo_first;
                    }
                }
                // A scoped reader sees a batch only when every unit it touched is in reach.
                let Some(granted) = granted else {
                    return Ok(out);
                };
                let mut seen = Vec::with_capacity(out.len());
                for batch in out {
                    let mut reached = true;
                    for unit in &batch.units {
                        if !crate::head_appointments_store::unit_reached(tx, org, unit.org_unit_id, &granted).await? {
                            reached = false;
                            break;
                        }
                    }
                    if reached {
                        seen.push(batch);
                    }
                }
                Ok(seen)
            })
        })
        .await
    }
}

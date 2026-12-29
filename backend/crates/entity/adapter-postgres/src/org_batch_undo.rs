//! "Undo" of a setup department batch (design OM §3.5, §5.4), and the replay of
//! a batch command.
//!
//! An undo puts every unit the batch touched back to its before-image (a
//! unit the batch created is dissolved), through the same writer, so a
//! department moved back to its old workplace takes its people's placement
//! back too. It is never blind: what `undo_order` finds in its way refuses the
//! whole undo (later batches first, LIFO). Setup only; the receipt's undo ends
//! at go-live.

use std::collections::HashMap;
use std::sync::Arc;

use console_entity_application::{Actor, OrgSetupReceipt};
use console_entity_domain::Refusal;
use console_entity_domain::head_appointments::HeadTargetKind;
use console_kernel_core::{AuditEvent, OrgId, WriteClass};
use console_platform_db::with_audits;
use serde_json::json;
use sqlx::Row;
use uuid::Uuid;

use crate::command::Outcome;
use crate::command::claim;
use crate::entity_batch_list::uuid;
use crate::org_batch::{Run, Step};
use crate::org_tree;
use crate::org_units::OrgUnitSetupWritePort;
use crate::undo_order::{ensure_last, waits};
use crate::{PgEntityError, PgEntityStore, Tx, admit, today_kst};

fn day(value: &serde_json::Value) -> Option<time::Date> {
    let format = &time::format_description::well_known::Iso8601::DATE;
    time::Date::parse(value.as_str()?, format).ok()
}

/// A replayed command's receipt, re-read from its batch row.
pub(crate) async fn replay(
    tx: &mut Tx<'_>,
    done: Outcome,
) -> Result<OrgSetupReceipt, PgEntityError> {
    let batch = done
        .target
        .ok_or_else(|| Refusal::not_found("org_setup_batch_not_found"))?;
    let steps: serde_json::Value =
        sqlx::query_scalar("SELECT steps FROM org_setup_batches WHERE id = $1")
            .bind(batch)
            .fetch_one(tx.as_mut())
            .await?;
    let steps: Vec<Step> = serde_json::from_value(steps)?;
    Ok(OrgSetupReceipt {
        batch_id: batch,
        change_mode: done.change_mode.unwrap_or_default(),
        units: steps.iter().map(Step::unit).collect(),
    })
}

/// Per unit, in the order the batch first touched it: the first step's before-image.
fn per_unit(steps: &[Step]) -> Vec<(Uuid, Option<crate::org_batch::Before>)> {
    let mut units: Vec<(Uuid, Option<crate::org_batch::Before>)> = Vec::new();
    for step in steps {
        if units.iter().all(|u| u.0 != step.org_unit_id) {
            units.push((step.org_unit_id, step.before.clone()));
        }
    }
    units
}

impl PgEntityStore {
    /// Undo the setup batch `batch`.
    ///
    /// # Errors
    /// `phase_not_setup`, `org_setup_batch_not_found`, `batch_not_undoable`
    /// (an undo), `batch_already_undone`, `undo_conflict` (a unit or its former
    /// parent changed since; remedy `undo_later_batches_first`),
    /// `undo_unit_in_use`, `undo_blocked`.
    pub async fn undo_org_setup_batch(
        &self,
        actor: &Actor,
        batch: Uuid,
        port: Arc<dyn OrgUnitSetupWritePort>,
    ) -> Result<OrgSetupReceipt, PgEntityError> {
        let actor = actor.clone();
        with_audits(&self.pool, actor.org, move |tx| {
            Box::pin(
                async move { undo_org_setup_batch_in_tx(tx, &actor, batch, port.as_ref()).await },
            )
        })
        .await
    }
}

/// Whether more than the people placed in what `batch` added stands in the way of its undo: a
/// later change to it, or a department added under it.
///
/// # Errors
/// Database faults.
pub async fn org_setup_batch_changed_in_tx(
    tx: &mut Tx<'_>,
    org: OrgId,
    batch: Uuid,
) -> Result<bool, PgEntityError> {
    let waits = waits(tx, org, None, &[batch]).await?;
    // People are said only when nothing before them is in the way.
    Ok(waits.get(&batch).is_some_and(|w| w.reason != "PEOPLE"))
}

/// [`PgEntityStore::undo_org_setup_batch`] inside the caller's transaction.
///
/// # Errors
/// As [`PgEntityStore::undo_org_setup_batch`].
pub async fn undo_org_setup_batch_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    batch: Uuid,
    port: &dyn OrgUnitSetupWritePort,
) -> Result<(OrgSetupReceipt, Vec<AuditEvent>), PgEntityError> {
    if let Some(done) = claim(
        tx,
        actor,
        "org_unit.setup_undo",
        json!({ "batch_id": batch }),
    )
    .await?
    {
        return Ok((replay(tx, done).await?, vec![]));
    }
    let admitted = admit(tx, WriteClass::OrgStructure).await?;
    let row = sqlx::query(
        "SELECT kind, steps, undone_by FROM org_setup_batches WHERE id = $1 FOR UPDATE",
    )
    .bind(batch)
    .fetch_optional(tx.as_mut())
    .await?
    .ok_or_else(|| Refusal::not_found("org_setup_batch_not_found"))?;
    if row.try_get::<String, _>("kind")? != "APPLY" {
        return Err(Refusal::conflict("batch_not_undoable", "an undo is not undone").into());
    }
    if row.try_get::<Option<Uuid>, _>("undone_by")?.is_some() {
        return Err(
            Refusal::conflict("batch_already_undone", "this batch was already undone").into(),
        );
    }
    let steps: Vec<Step> = serde_json::from_value(row.try_get("steps")?)?;
    let units = per_unit(&steps);
    // The former parents too: one dissolved meanwhile would be read as standing.
    let parents = units
        .iter()
        .filter_map(|u| uuid(&u.1.as_ref()?.attributes["parent_id"]));
    let ids: Vec<Uuid> = units.iter().map(|u| u.0).chain(parents).collect();
    org_tree::lock_units(tx, &ids).await?;
    ensure_last(tx, actor, batch, "undo_unit_in_use").await?;
    let today = today_kst(tx).await?;
    let mut run = Run {
        actor,
        port,
        admitted,
        today,
        batch: Uuid::new_v4(),
        legacy: false,
        refs: HashMap::new(),
        steps: Vec::new(),
        events: Vec::new(),
    };
    // Reverse order: children the batch created go before their
    // parents; parents it dissolved come back before children.
    for (i, (id, before)) in units.into_iter().rev().enumerate() {
        let head = org_tree::head(tx, id)
            .await?
            .ok_or_else(|| Refusal::not_found("org_unit_not_found"))?;
        let attributes = match before {
            Some(before) => before.attributes,
            None => {
                let mut attributes = head.attributes.clone();
                attributes["status"] = json!("dissolved");
                attributes
            }
        };
        // The revert takes the day of the change it takes back, so a dated batch
        // leaves no trace in its own past and can be entered again on that day.
        if let Some(day) = day(&head.attributes["effective_from"]) {
            run.today = day;
        }
        // The chart reads heads from their appointments: the revert's head goes there too, from
        // the day it was in office.
        let named = |a: &serde_json::Value| {
            a["head_employee_id"]
                .as_str()
                .and_then(|h| Uuid::parse_str(h).ok())
        };
        let (was, restored) = (named(&head.attributes), named(&attributes));
        let since = day(&attributes["head_since"]).unwrap_or(run.today);
        let dissolved = attributes["status"] == "dissolved";
        // A dissolution ended its heads: the unit it brings back has to name them again.
        let revived = head.attributes["status"] == "dissolved";
        run.write(
            tx,
            i,
            None,
            Some((id, head)),
            attributes,
            "org_unit.setup_revert",
        )
        .await?;
        if dissolved {
            crate::head_timeline::end_unit_heads_in_tx(tx, id, run.today).await?;
        } else if restored != was || revived {
            if let Some(was) = was.filter(|_| !revived) {
                crate::head_setup::undo(tx, HeadTargetKind::OrgUnit, id, was, today).await?;
            }
            let since = crate::head_setup::Start {
                on: since,
                derived: !revived,
            };
            crate::org_details::record_head(tx, &run, id, restored, since).await?;
        }
    }
    let undo = run.batch;
    let out = run.record(tx, "UNDO", Some(batch)).await?;
    sqlx::query("UPDATE org_setup_batches SET undone_by = $2 WHERE id = $1")
        .bind(batch)
        .bind(undo)
        .execute(tx.as_mut())
        .await?;
    Ok(out)
}

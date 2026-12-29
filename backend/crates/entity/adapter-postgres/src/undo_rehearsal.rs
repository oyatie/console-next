// SPDX-License-Identifier: LicenseRef-Proprietary
//! What undoing a setup batch does to people: the undo itself, run in a transaction that is
//! always rolled back, so its answer and its refusals are the ones the undo gives.

use std::collections::HashMap;
use std::sync::Arc;

use console_entity_application::{Actor, UndoRehearsal};
use console_platform_db::with_org_rollback;
use uuid::Uuid;

use crate::entity_batch_undo::undo_entity_setup_batch_in_tx;
use crate::org_batch_undo::undo_org_setup_batch_in_tx;
use crate::org_units::OrgUnitSetupWritePort;
use crate::{PgEntityError, PgEntityStore, Tx};

/// Department, workplace and legal entity.
type Placement = (Option<Uuid>, Option<Uuid>, Option<Uuid>);

impl PgEntityStore {
    /// How many people [`Self::undo_org_setup_batch`] would place elsewhere now.
    ///
    /// # Errors
    /// As [`Self::undo_org_setup_batch`].
    pub async fn rehearse_org_setup_undo(
        &self,
        actor: &Actor,
        batch: Uuid,
        port: Arc<dyn OrgUnitSetupWritePort>,
    ) -> Result<UndoRehearsal, PgEntityError> {
        let actor = rehearsing(actor);
        with_org_rollback(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                let before = placements(tx).await?;
                undo_org_setup_batch_in_tx(tx, &actor, batch, port.as_ref()).await?;
                settled(tx, &before).await
            })
        })
        .await
    }

    /// How many people [`Self::undo_entity_setup_batch`] would place elsewhere now.
    ///
    /// # Errors
    /// As [`Self::undo_entity_setup_batch`].
    pub async fn rehearse_entity_setup_undo(
        &self,
        actor: &Actor,
        batch: Uuid,
        port: Arc<dyn OrgUnitSetupWritePort>,
    ) -> Result<UndoRehearsal, PgEntityError> {
        let actor = rehearsing(actor);
        with_org_rollback(&self.pool, actor.org, move |tx| {
            Box::pin(async move {
                let before = placements(tx).await?;
                undo_entity_setup_batch_in_tx(tx, &actor, batch, port.as_ref()).await?;
                settled(tx, &before).await
            })
        })
        .await
    }
}

/// The undo claims a command id; this one goes with the rollback.
fn rehearsing(actor: &Actor) -> Actor {
    Actor {
        command_id: Some(Uuid::new_v4()),
        ..actor.clone()
    }
}

/// The checks a commit would run, then the people whose placement is another one.
async fn settled(
    tx: &mut Tx<'_>,
    before: &HashMap<Uuid, Placement>,
) -> Result<UndoRehearsal, PgEntityError> {
    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(tx.as_mut())
        .await?;
    let after = placements(tx).await?;
    let moved = after
        .iter()
        .filter(|(person, now)| before.get(person) != Some(now))
        .count();
    Ok(UndoRehearsal {
        people: i64::try_from(moved).unwrap_or(i64::MAX),
    })
}

type PlacementRow = (Uuid, Option<Uuid>, Option<Uuid>, Option<Uuid>);

/// shortcut: reads every person's placement, twice per rehearsal; narrow it to the batch's
/// units if a tenant ever sets up with tens of thousands of people.
async fn placements(tx: &mut Tx<'_>) -> Result<HashMap<Uuid, Placement>, PgEntityError> {
    let rows: Vec<PlacementRow> = sqlx::query_as(
        "SELECT e.id, e.org_unit_id, a.workplace_id, a.legal_entity_id FROM employees e \
         LEFT JOIN employment_assignments a ON a.employee_id = e.id AND a.superseded_at IS NULL AND a.valid_to IS NULL",
    )
    .fetch_all(tx.as_mut())
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, unit, workplace, entity)| (id, (unit, workplace, entity)))
        .collect())
}

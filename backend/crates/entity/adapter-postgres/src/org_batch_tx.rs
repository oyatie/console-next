// SPDX-License-Identifier: LicenseRef-Proprietary
//! A setup department batch inside a transaction the caller holds: the batch routes' own
//! body, and the door a setup import uses to create its departments with its people.

use std::collections::HashMap;

use console_entity_application::{Actor, OrgSetupOp, OrgSetupReceipt};
use console_entity_domain::Refusal;
use console_kernel_core::{AuditEvent, WriteClass};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::command::claim;
use crate::org_batch::{BatchMode, MAX_OPS, Run};
use crate::org_batch_undo::replay;
use crate::org_tree;
use crate::org_units::OrgUnitSetupWritePort;
use crate::{PgEntityError, Tx, admit, today_kst};

/// [`PgEntityStore::apply_org_setup_batch`] inside the caller's transaction.
///
/// # Errors
/// As [`PgEntityStore::apply_org_setup_batch`].
pub async fn org_setup_batch_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    ops: &[OrgSetupOp],
    port: &dyn OrgUnitSetupWritePort,
) -> Result<(OrgSetupReceipt, Vec<AuditEvent>), PgEntityError> {
    let request = json!({ "ops": ops });
    let batch = ("org_unit.setup_batch", request, ops, BatchMode::Setup, None);
    batch_in_tx(tx, actor, batch, port).await
}

pub(crate) async fn batch_in_tx(
    tx: &mut Tx<'_>,
    actor: &Actor,
    (action, request, ops, mode, effective): (
        &'static str,
        Value,
        &[OrgSetupOp],
        BatchMode,
        Option<time::Date>,
    ),
    port: &dyn OrgUnitSetupWritePort,
) -> Result<(OrgSetupReceipt, Vec<AuditEvent>), PgEntityError> {
    if let Some(done) = claim(tx, actor, action, request).await? {
        return Ok((replay(tx, done).await?, vec![]));
    }
    let admitted = if mode == BatchMode::Direct {
        crate::org_usage::admit_direct(tx, actor, port, ops).await?
    } else {
        admit(tx, WriteClass::OrgStructure).await?
    };
    if ops.is_empty() || ops.len() > MAX_OPS {
        return Err(Refusal::field("ops", "out_of_range").into());
    }
    let named: Vec<Uuid> = ops.iter().flat_map(crate::org_ops::named_units).collect();
    org_tree::lock_units(tx, &named).await?;
    let today = crate::org_batch_date::effective(effective, today_kst(tx).await?)?;
    let mut run = Run {
        actor,
        port,
        admitted,
        today,
        batch: Uuid::new_v4(),
        legacy: mode != BatchMode::Setup,
        refs: HashMap::new(),
        steps: Vec::new(),
        events: Vec::new(),
    };
    for (i, op) in ops.iter().enumerate() {
        crate::org_ops::apply(tx, &mut run, i, op).await?;
    }
    run.record(tx, "APPLY", None).await
}

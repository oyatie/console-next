// SPDX-License-Identifier: LicenseRef-Proprietary
//! A setup import's organisation. The dry run plans the legal entities, workplaces and
//! departments the file names against every legal entity on file; the apply creates what it
//! planned in its own transaction, before its
//! people: drafts under the ids the plan names, departments as one setup batch. A batch's
//! departments take ids of their own, which replace the planned ones in the rows and in the
//! stored plan the settle reads. The run keeps what it created, so its rollback removes it.

use std::collections::BTreeMap;

use crate::import::types::StoredEmployeeImportRow;
use console_entity_adapter_postgres::name_evidence::entities_on_file;
use console_entity_adapter_postgres::{
    Draft, OrgUnitSetupWritePort, create_drafts_in_tx, org_setup_batch_in_tx,
    undo_org_setup_batch_in_tx, void_drafts_in_tx,
};
use console_entity_application::{Actor, EntityScope, OrgParent, OrgSetupOp};
use console_hr_domain::import::plan::{Decisions, ImportRow, PlanFacts, PlannedRow};
use console_hr_domain::import::setup_org::{EntityOnFile, SetupOrg, setup_plan};
use console_kernel_core::{AuditEvent, OrgId, TraceContext, UserId};
use serde_json::{Value, json};
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;

fn actor(org: OrgId, user: UserId) -> Actor {
    Actor {
        org,
        user,
        trace: TraceContext::generate(),
        command_id: Some(Uuid::new_v4()),
        scope: EntityScope::Tenant,
    }
}

pub(super) fn entity_error(error: console_entity_adapter_postgres::PgEntityError) -> HrError {
    HrError::internal(format!(
        "the setup organisation could not be written: {error}"
    ))
}

fn day(text: Option<&String>) -> Option<time::Date> {
    text.and_then(|d| console_hr_domain::text::parse_yyyy_mm_dd(d).ok())
}

/// During setup a row is read under the registered name a second legal entity column gives
/// beside its short one, so the legal entity is created once, under that name. An operator's
/// repair of the company cell stands.
pub(crate) fn formal_names(stored: &[StoredEmployeeImportRow], rows: &mut [ImportRow]) {
    for (source, row) in stored.iter().zip(rows) {
        let formal = &source.source_metadata["company_formal"];
        let short = formal["short"].as_str().unwrap_or_default();
        if let Some(text) = formal["text"].as_str()
            && row.company.trim() == short.trim()
        {
            text.clone_into(&mut row.company);
        }
    }
}

/// The rows planned during setup, against the legal entities on file as the legal entity
/// screens compare their names, with what the apply creates.
///
/// # Errors
/// A database fault.
pub(crate) async fn plan_setup(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    rows: &[ImportRow],
    facts: &PlanFacts<'_>,
    decisions: &Decisions,
    run: Uuid,
) -> Result<(Vec<PlannedRow>, Decisions, SetupOrg), HrError> {
    let entities: Vec<EntityOnFile> = (entities_on_file(tx).await)
        .map_err(|e| HrError::internal(e.to_string()))?
        .into_iter()
        .map(|e| EntityOnFile {
            id: e.id,
            name: e.name,
            registration_numbers: e.registration_numbers,
            closed: e.closed,
            workplaces: e.workplaces,
        })
        .collect();
    let names = console_entity_domain::names::name_key as fn(&str) -> String;
    Ok(setup_plan(rows, facts, decisions, (&entities, names), run))
}

/// Creates `setup` and returns `rows` with each planned department id replaced by the
/// created one, and the audit events.
///
/// # Errors
/// The org tree's refusal (the tenant went live since the dry run, a name now taken), a
/// missing org-tree writer, or a database fault.
pub(crate) async fn create_setup_org(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, user, run): (OrgId, UserId, Uuid),
    rows: Value,
    setup: &SetupOrg,
    port: Option<&dyn OrgUnitSetupWritePort>,
) -> Result<(Value, Vec<AuditEvent>), HrError> {
    if setup.is_empty() {
        return Ok((rows, Vec::new()));
    }
    // Once live, the organisation changes through its own screens, never as an import's side effect.
    if !crate::import::plan_facts::in_setup(tx, *org.as_uuid()).await? {
        return Err(HrError::from_kernel(
            console_kernel_core::KernelError::conflict(
                "the organisation is created from a file only while the tenant sets up",
            ),
        ));
    }
    let port = port.ok_or_else(|| HrError::internal("the import has no org-tree writer"))?;
    let entities: Vec<Draft> = (setup.legal_entities.iter())
        .map(|e| Draft {
            id: e.id,
            name: e.name.clone(),
            opened: day(e.opened.as_ref()),
            opened_on: None,
        })
        .collect();
    let workplaces: Vec<(Uuid, Draft)> = (setup.workplaces.iter())
        .map(|w| {
            let draft = Draft {
                id: w.id,
                name: w.name.clone(),
                opened: day(w.opened.as_ref()),
                opened_on: None,
            };
            (w.legal_entity_id, draft)
        })
        .collect();
    let mut events = create_drafts_in_tx(tx, &actor(org, user), (&entities, &workplaces), port)
        .await
        .map_err(entity_error)?;
    let mut created = BTreeMap::<String, String>::new();
    let mut batch = None;
    if !setup.departments.is_empty() {
        let planned = |id: Uuid| setup.departments.iter().any(|d| d.id == id);
        let ops: Vec<OrgSetupOp> = (setup.departments.iter())
            .map(|d| OrgSetupOp::Create {
                client_ref: Some(d.id.to_string()),
                name: Some(d.name.clone()),
                parent: OrgParent {
                    workplace_id: d.parent_id.is_none().then_some(d.workplace_id),
                    parent_org_unit_id: d.parent_id.filter(|p| !planned(*p)),
                    parent_ref: (d.parent_id.filter(|p| planned(*p))).map(|p| p.to_string()),
                },
                code: None,
                head_employee_id: None,
            })
            .collect();
        let (receipt, more) = org_setup_batch_in_tx(tx, &actor(org, user), &ops, port)
            .await
            .map_err(entity_error)?;
        events.extend(more);
        for unit in receipt.units {
            if let Some(planned) = unit.client_ref {
                created.insert(planned, unit.org_unit_id.to_string());
            }
        }
        batch = Some(receipt.batch_id);
    }
    let swap = |text: String| {
        (created.iter()).fold(text, |text, (planned, real)| text.replace(planned, real))
    };
    let unreadable = |_| HrError::internal("the planned rows could not be rewritten");
    let rows = serde_json::from_str(&swap(rows.to_string())).map_err(unreadable)?;
    let stored: Value = sqlx::query_scalar(
        "SELECT dry_run_summary FROM data_import_runs WHERE org_id = $1 AND id = $2",
    )
    .bind(org.as_uuid())
    .bind(run)
    .fetch_one(tx.as_mut())
    .await?;
    let mut stored: Value = serde_json::from_str(&swap(stored.to_string())).map_err(unreadable)?;
    stored["setup_created"] = json!({
        "legal_entities": setup.legal_entities.iter().map(|e| e.id).collect::<Vec<_>>(),
        "workplaces": setup.workplaces.iter().map(|w| w.id).collect::<Vec<_>>(),
        "department_batch": batch,
    });
    sqlx::query("UPDATE data_import_runs SET dry_run_summary = $3 WHERE org_id = $1 AND id = $2")
        .bind(org.as_uuid())
        .bind(run)
        .bind(&stored)
        .execute(tx.as_mut())
        .await?;
    Ok((rows, events))
}

/// Removes what the run's apply created for its organisation, once its people are gone:
/// the departments' batch is undone, then the drafted workplaces and legal entities are
/// voided. A run that created nothing is left as it is, and so is what it created once the
/// tenant is live: from then on the organisation changes through its own governed path.
///
/// # Errors
/// The org tree's refusal (someone was placed there since), a missing org-tree writer,
/// or a database fault.
pub(crate) async fn remove_setup_org(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, user, run): (OrgId, UserId, Uuid),
    port: Option<&dyn OrgUnitSetupWritePort>,
) -> Result<Vec<AuditEvent>, HrError> {
    let created: Option<Value> = sqlx::query_scalar(
        "SELECT dry_run_summary->'setup_created' FROM data_import_runs WHERE org_id = $1 AND id = $2",
    )
    .bind(org.as_uuid())
    .bind(run)
    .fetch_one(tx.as_mut())
    .await?;
    let Some(created) = created.filter(|c| !c.is_null()) else {
        return Ok(Vec::new());
    };
    if !crate::import::plan_facts::in_setup(tx, *org.as_uuid()).await? {
        return Ok(Vec::new());
    }
    let port = port.ok_or_else(|| HrError::internal("the import has no org-tree writer"))?;
    let ids = |key: &str| -> Vec<Uuid> {
        (created[key].as_array().into_iter().flatten())
            .filter_map(|id| id.as_str().and_then(|id| Uuid::parse_str(id).ok()))
            .collect()
    };
    let mut events = Vec::new();
    let who = actor(org, user);
    if let Some(batch) = created["department_batch"]
        .as_str()
        .and_then(|id| Uuid::parse_str(id).ok())
    {
        step(tx).await?;
        let undone = undo_org_setup_batch_in_tx(tx, &who, batch, port).await;
        events.extend(kept(tx, undone.map(|(_, undone)| undone)).await?);
    }
    // Workplaces first: a legal entity goes only once nothing under it is left.
    let (entities, workplaces) = (ids("legal_entities"), ids("workplaces"));
    let singles = (workplaces.iter().map(|w| (None, Some(*w))))
        .chain(entities.iter().map(|e| (Some(*e), None)));
    for (entity, workplace) in singles {
        let (entity, workplace) = (Vec::from_iter(entity), Vec::from_iter(workplace));
        step(tx).await?;
        let ids = (&entity[..], &workplace[..]);
        let voided = void_drafts_in_tx(tx, &who, ids, "IMPORT_ROLLBACK", port).await;
        events.extend(kept(tx, voided).await?);
    }
    Ok(events)
}

/// Opens a removal step. The step is always released, never left open: the rollback then
/// marks its run, and the run record must be written by the transaction itself, not a step.
async fn step(tx: &mut sqlx::Transaction<'_, Postgres>) -> Result<(), HrError> {
    sqlx::query("SAVEPOINT setup_org_step")
        .execute(tx.as_mut())
        .await?;
    Ok(())
}

/// A removal step's events, kept; a record someone placed people in or changed since is kept
/// instead (the step is undone), as the people of a later run stay.
async fn kept(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    done: Result<Vec<AuditEvent>, console_entity_adapter_postgres::PgEntityError>,
) -> Result<Vec<AuditEvent>, HrError> {
    use console_entity_adapter_postgres::PgEntityError;
    match done {
        Ok(events) => {
            sqlx::query("RELEASE SAVEPOINT setup_org_step")
                .execute(tx.as_mut())
                .await?;
            Ok(events)
        }
        Err(PgEntityError::Refused(refusal))
            if refusal.kind == console_kernel_core::ErrorKind::Conflict =>
        {
            for undo in [
                "ROLLBACK TO SAVEPOINT setup_org_step",
                "RELEASE SAVEPOINT setup_org_step",
            ] {
                sqlx::query(undo).execute(tx.as_mut()).await?;
            }
            Ok(Vec::new())
        }
        Err(error) => Err(entity_error(error)),
    }
}

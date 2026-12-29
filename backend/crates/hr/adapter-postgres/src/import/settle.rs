//! After the leave command applied a run: every person the run inserted gets
//! what a registration gives them. A current employee opens the canonical
//! employment (through the Employment owner; without it an org change refuses
//! them as unbound). Then the profile, placement and correction-ledger rows of
//! the run (MR-7, `settle_facts`), and the ONBOARD of whoever starts from the
//! go-live day on (`settle_hires`). A former employee (migration) gets nothing:
//! their history starts and ends before the product.

use console_hr_domain::import::rrn_value::RrnVault;
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext, UserId};
use console_ontology_canonical_adapter_postgres::employment;
use console_platform_db::insert_audit_event;
use serde_json::json;
use sqlx::{Postgres, Transaction};
use std::{future::Future, pin::Pin, sync::Arc};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::HrError;
use crate::import::apply_job::{ApplyJob, progress_audit, write_job};
use crate::import::apply_report::register_gaps_in;
use crate::import::settle_facts::{record_import_facts, recorded_json};
use crate::import::settle_hires::{Hires, record_hires};
use crate::import::settle_setup::record_setup_facts;

/// Rows one settle step covers inside the atomic apply transaction.
/// a constant; a settings key if operators ever need to tune it.
pub const SETTLE_CHUNK_ROWS: usize = 100;

/// One settle step: the plan rows it covers, whether it is the run's
/// last, and the job to store with it (its progress, audited).
pub struct Chunk<'a> {
    pub keys: &'a [String],
    pub last: bool,
    pub job: Option<ApplyJob>,
}

/// The plan rows of an applied run in plan order: the settle's unit of work
/// and of progress.
pub async fn settle_keys(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    run_id: Uuid,
) -> Result<Vec<String>, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT plan.row->>'source_key' FROM data_import_runs r \
         CROSS JOIN LATERAL jsonb_array_elements(r.dry_run_summary->'rows') \
           WITH ORDINALITY plan(row, n) \
         WHERE r.org_id = $1 AND r.id = $2 ORDER BY plan.n",
    )
    .bind(org.as_uuid())
    .bind(run_id)
    .fetch_all(tx.as_mut())
    .await?)
}

type SettleFuture<'a> = Pin<Box<dyn Future<Output = Result<usize, HrError>> + Send + 'a>>;

/// Builds the settle write for the apply's audited transaction. Existing writes
/// are skipped so pre-existing interrupted runs can still finish safely.
pub fn settle_chunk(
    org: OrgId,
    actor: UserId,
    run_id: Uuid,
    chunk: Chunk<'_>,
    rrn_vault: Option<Arc<dyn RrnVault>>,
) -> impl for<'a> FnOnce(&'a mut Transaction<'_, Postgres>) -> SettleFuture<'a> + use<> {
    let org_uuid = *org.as_uuid();
    let Chunk { keys, last, job } = chunk;
    let keys = keys.to_vec();
    move |tx| {
        Box::pin(async move {
            // The tenant's recording lock first, as a form write takes it before a person's row:
            // the chunk writes the people it inserted before it records their numbers.
            crate::import::identities::lock_recording(tx, org_uuid).await?;
            // Serializes a concurrent second apply of the run (the leave
            // command replays it), which then finds everything settled.
            sqlx::query("SELECT 1 FROM data_import_runs WHERE org_id = $1 AND id = $2 FOR UPDATE")
                .bind(org_uuid)
                .bind(run_id)
                .execute(tx.as_mut())
                .await?;
            sqlx::query("SELECT set_config('app.employee_import_run', $1, true)")
                .bind(run_id.to_string())
                .execute(tx.as_mut())
                .await?;
            let people: Vec<(Uuid, String, Option<Uuid>)> = sqlx::query_as(
                "SELECT e.id, e.employment_status, e.org_unit_id \
                 FROM import_run_row_snapshots s \
                 JOIN employees e ON e.org_id = s.org_id AND e.id = s.employee_id \
                 WHERE s.org_id = $1 AND s.run_id = $2 AND s.outcome = 'INSERTED' \
                   AND s.source_key = ANY($3) \
                 ORDER BY e.created_at, e.id",
            )
            .bind(org_uuid)
            .bind(run_id)
            .bind(&keys)
            .fetch_all(tx.as_mut())
            .await?;
            let current: Vec<Uuid> = (people.iter())
                .filter(|(_, status, _)| !matches!(status.as_str(), "PRE_HIRE" | "EXITED"))
                .map(|(id, ..)| *id)
                .collect();
            let (opened, unappointed) = appoint(tx, org, actor, &current).await?;
            crate::import::effects::record_all(tx, org_uuid, run_id, "employment_opened", &opened)
                .await?;
            let appointed = opened.len();
            let recorded =
                record_import_facts(tx, org_uuid, *actor.as_uuid(), run_id, &keys).await?;
            let setup = record_setup_facts(
                tx,
                org_uuid,
                *actor.as_uuid(),
                run_id,
                (&keys, last),
                rrn_vault.as_deref(),
            )
            .await?;
            crate::import::effects::assign_home_branches(
                tx,
                org_uuid,
                *actor.as_uuid(),
                run_id,
                &keys,
            )
            .await?;
            let hires = if last {
                record_hires(tx, org_uuid, *actor.as_uuid(), run_id).await?
            } else {
                Hires::default()
            };
            crate::import::effects::capture_heads(tx, org_uuid, run_id, &keys).await?;
            if last {
                sqlx::query(
                    "UPDATE data_import_runs SET rollback_ledger_complete = true \
                     WHERE org_id = $1 AND id = $2",
                )
                .bind(org_uuid)
                .bind(run_id)
                .execute(tx.as_mut())
                .await?;
            }
            let bound = people.iter().filter(|p| p.2.is_some()).count();
            let audit = AuditEvent::new(
                Some(actor),
                AuditAction::new("employee.import.settle").map_err(HrError::from_kernel)?,
                "data_import_run",
                run_id.to_string(),
                TraceContext::generate(),
                OffsetDateTime::now_utc(),
            )
            .with_source(console_kernel_core::AuditSource::Import)
            .with_org(org)
            .with_snapshots(
                None,
                Some(json!({
                    "inserted": people.len(),
                    "appointed": appointed,
                    "onboard_scheduled": hires.scheduled,
                    "onboarded": hires.started,
                    "unappointed": unappointed,
                    "org_unit_bound": bound,
                    "recorded": recorded_json(&recorded),
                    "setup_leaves": setup.leaves,
                    "identities_recorded": setup.identities,
                })),
            );
            // The last chunk always says so: its event is the one that tells
            // the screen the job is done (r3:hire-02).
            let hired = hires.scheduled + hires.started;
            let wrote = appointed + hired + unappointed.len() + setup.leaves + setup.identities > 0
                || recorded.any()
                || last;
            let mut audits = if wrote { vec![audit] } else { Vec::new() };
            // r3:hire-16: the done job's report says what the register still lacks,
            // read after this last chunk's writes.
            let mut job = job;
            if let Some(report) = job
                .as_mut()
                .and_then(|j| j.report.as_mut())
                .filter(|_| last)
            {
                report.register_gaps = Some(register_gaps_in(tx, org_uuid, run_id).await?);
            }
            if let Some(job) = &job
                && last
            {
                write_job(tx, org_uuid, job).await?;
                audits.push(progress_audit(org, job)?);
            }
            for event in audits {
                insert_audit_event(tx, &event).await?;
            }
            Ok(bound)
        })
    }
}

/// Opens the canonical employment of the current `people` in one owner write:
/// `(employee, employment)` for each appointed, and the ones left unappointed.
/// When the owner refuses one of them (blank company, hire date in a closed
/// period, unknown unit or position reference), that write is undone and each
/// is appointed alone, so only the refused stay unappointed and the audit row
/// names them.
async fn appoint(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    actor: UserId,
    people: &[Uuid],
) -> Result<(Vec<(Uuid, Uuid)>, Vec<Uuid>), HrError> {
    let refused = |error: &employment::EmploymentError| {
        matches!(
            error,
            employment::EmploymentError::Blocked(_)
                | employment::EmploymentError::Frozen(_)
                | employment::EmploymentError::UnknownOrgUnit(_)
                | employment::EmploymentError::UnknownJobPosition(_)
        )
    };
    let employment_of = |result: &serde_json::Value| {
        serde_json::from_value::<Uuid>(result["employment_id"].clone())
            .map_err(|_| HrError::internal("appointment receipt has no employment id"))
    };
    if people.is_empty() {
        return Ok((Vec::new(), Vec::new()));
    }
    sqlx::query("SAVEPOINT import_settle_appoint")
        .execute(tx.as_mut())
        .await?;
    match employment::appoint_legacy_heads_in_tx(tx, org, actor, people).await {
        Ok(receipts) => {
            sqlx::query("RELEASE SAVEPOINT import_settle_appoint")
                .execute(tx.as_mut())
                .await?;
            let opened = receipts
                .iter()
                .map(|(id, receipt)| Ok((*id, employment_of(receipt.result())?)))
                .collect::<Result<_, HrError>>()?;
            return Ok((opened, Vec::new()));
        }
        Err(error) if refused(&error) => {
            sqlx::query("ROLLBACK TO SAVEPOINT import_settle_appoint")
                .execute(tx.as_mut())
                .await?;
            sqlx::query("RELEASE SAVEPOINT import_settle_appoint")
                .execute(tx.as_mut())
                .await?;
        }
        Err(error) => return Err(error.into()),
    }
    let (mut opened, mut unappointed) = (Vec::new(), Vec::new());
    for id in people {
        match employment::appoint_legacy_head_in_tx(tx, org, actor, *id).await {
            Ok(Some(receipt)) => opened.push((*id, employment_of(receipt.result())?)),
            Ok(None) => {}
            Err(error) if refused(&error) => unappointed.push(*id),
            Err(error) => return Err(error.into()),
        }
    }
    Ok((opened, unappointed))
}

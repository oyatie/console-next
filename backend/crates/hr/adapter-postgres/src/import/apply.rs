//! BW-10 7: apply is bound to the dry run the operator saw. It re-plans the
//! run with the stored decisions against the live roster; any difference is
//! 409 `rows_changed_since_preview` naming the rows. The leave command then
//! writes the plan (one statement, all or nothing), and the settle opens what
//! the new people need: the canonical employment of a current employee, the
//! SCHEDULED ONBOARD of a pending-hire one. W11: both run as a job
//! (`apply_drive`).

use console_hr_domain::import::plan::{Decisions, PlannedRow};
use console_hr_domain::import::rrn_value::RrnVault;
use console_hr_domain::import::setup_org::SetupOrg;
use console_kernel_core::{KernelError, TraceContext, UserId};
use console_leave_adapter_postgres::PgLeaveError;
use console_platform_db::DbError;
use serde_json::{Value, json};
use sqlx::Postgres;
use std::{collections::BTreeMap, future::Future};
use uuid::Uuid;

use crate::import::apply_job::require_row_limit;
use crate::import::apply_rows::{as_they_stand, batch_rows};
use crate::import::company::entity_names;
use crate::import::dry_run::{RunPlan, plan_digest, plan_run};
use crate::import::store::import_run_for_update;
use crate::import::types::EmployeeImportReport;
use crate::{HrError, HrService};

tokio::task_local! { static SUPPORT_REFERENCE: String; }

/// Keep the transport reference across detached work and log-level filters.
pub async fn with_apply_support_reference<F: Future>(reference: String, work: F) -> F::Output {
    SUPPORT_REFERENCE.scope(reference, work).await
}

pub(super) fn apply_support_reference() -> String {
    SUPPORT_REFERENCE
        .try_with(Clone::clone)
        .unwrap_or_else(|_| TraceContext::generate().trace_id().to_owned())
}

/// Name → ids of every ACTIVE Site/Department/Team in the armed tenant, except a workplace's
/// own unit: it carries the workplace's name and is never a department a file names.
pub async fn active_org_units_by_name(
    tx: &mut sqlx::Transaction<'_, Postgres>,
) -> Result<BTreeMap<String, Vec<Uuid>>, HrError> {
    let rows: Vec<(Uuid, String)> = sqlx::query_as(
        "SELECT u.id, latest.attributes->>'name' FROM org_units u \
         JOIN LATERAL ( \
             SELECT attributes FROM org_unit_revisions r \
             WHERE r.org_id = u.org_id AND r.org_unit_id = u.id \
             ORDER BY r.version DESC LIMIT 1 \
         ) latest ON true \
         WHERE latest.attributes->>'kind' IN ('site', 'department', 'team') \
           AND COALESCE(latest.attributes->>'status', 'active') <> 'dissolved' \
           AND latest.attributes->>'name' IS NOT NULL \
           AND NOT EXISTS ( \
               SELECT 1 FROM org_unit_placements p \
               WHERE p.org_id = u.org_id AND p.org_unit_id = u.id \
                 AND p.represents_workplace AND p.valid_to IS NULL \
           )",
    )
    .fetch_all(tx.as_mut())
    .await?;
    let mut by_name = BTreeMap::<String, Vec<Uuid>>::new();
    for (id, name) in rows {
        by_name.entry(name).or_default().push(id);
    }
    Ok(by_name)
}

pub(crate) fn conflict(code: &'static str, message: &str, refusals: Value) -> HrError {
    HrError {
        errors: None,
        status: http::StatusCode::CONFLICT,
        code,
        message: message.to_owned(),
        refusals: Some(Box::new(refusals)),
    }
}

/// The rows whose plan differs from the one the dry run stored.
fn changed_rows(stored: &Value, now: &[PlannedRow]) -> Value {
    let before: BTreeMap<&str, &Value> = stored["rows"]
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| Some((row["source_key"].as_str()?, row)))
                .collect()
        })
        .unwrap_or_default();
    let changed: Vec<Value> = now
        .iter()
        .filter(|row| before.get(row.source_key.as_str()) != Some(&&json!(row)))
        .map(|row| {
            json!({
                "source_key": row.source_key,
                "sheet": row.sheet,
                "row": row.row,
                "outcome_before": before.get(row.source_key.as_str()).map(|b| b["outcome"].clone()),
                "outcome_now": row.outcome,
            })
        })
        .collect();
    json!(changed)
}

/// Typed refusals from the atomic import command; database details stay private.
pub(crate) fn apply_failure(error: PgLeaveError) -> HrError {
    if let PgLeaveError::Db(DbError::Sqlx(sqlx)) = &error
        && let Some(db) = sqlx.as_database_error()
    {
        if let Some(sqlstate @ ("42501" | "25P04" | "57014")) = db.code().as_deref() {
            let support_reference = apply_support_reference();
            tracing::warn!(sqlstate, %support_reference, "import command refused by the database");
            return if sqlstate == "42501" {
                HrError::from_kernel(
                    KernelError::forbidden("the import command was not admitted")
                        .with_code("import_apply_forbidden"),
                )
            } else {
                HrError {
                    code: "import_apply_timed_out",
                    ..HrError::unavailable(
                        "the import exceeded the server time limit; nothing was written",
                    )
                }
            };
        }
        if db.message() == "employee_import_batch.rows_changed" {
            let source_key = db
                .try_downcast_ref::<sqlx::postgres::PgDatabaseError>()
                .and_then(|pg| pg.detail().map(str::to_owned));
            return conflict(
                "rows_changed_since_preview",
                "the roster changed after the dry run; run it again",
                json!([{ "source_key": source_key }]),
            );
        }
        if db.code().as_deref() == Some("23505") {
            let support_reference = apply_support_reference();
            tracing::warn!(
                constraint = db.constraint(),
                %support_reference,
                "import apply hit unique constraint conflict"
            );
            if db.constraint() == Some("employees_prehire_not_issued_identity_idx") {
                return conflict(
                    "duplicate_candidate",
                    "a pending hire with the same name and birth date already exists without an issued identifier",
                    json!([]),
                );
            }
            if db.constraint() != Some("employees_org_employee_number_key") {
                return conflict(
                    "rows_changed_since_preview",
                    "the roster changed after the dry run; run it again",
                    json!([]),
                );
            }
        }
    }
    HrError::from_leave_store(error)
}

/// What the checked re-plan hands to the leave command.
pub(crate) enum Checked {
    Replay(EmployeeImportReport),
    /// The rows to write, during setup the organisation to create first, and the own lines of a
    /// sole-holder operations account to flag.
    Apply(Value, SetupOrg, Vec<(UserId, Uuid)>),
}

pub(crate) async fn check_and_build(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    (run_id, actor): (Uuid, UserId),
    digest: &str,
    skip_unresolved: bool,
    vault: Option<&dyn RrnVault>,
) -> Result<Checked, HrError> {
    let run = import_run_for_update(tx, org_uuid, run_id).await?;
    if run.entity_type != "employee_hr" {
        return Err(HrError::validation(
            "import run entity_type is not employee_hr",
        ));
    }
    let (status, summary, stored_digest, decisions): (String, Value, Option<String>, Value) =
        sqlx::query_as(
            "SELECT status, CASE WHEN status = 'APPLIED' THEN apply_summary ELSE dry_run_summary END, \
                    dry_run_digest, dry_run_decisions \
             FROM data_import_runs WHERE org_id = $1 AND id = $2",
        )
        .bind(org_uuid)
        .bind(run_id)
        .fetch_one(tx.as_mut())
        .await?;
    if status == "APPLIED" && stored_digest.as_deref() == Some(digest) {
        let report = serde_json::from_value(summary)
            .map_err(|_| HrError::internal("stored import report is unreadable"))?;
        return Ok(Checked::Replay(report));
    }
    if status != "DRY_RUN" {
        return Err(HrError::from_kernel(KernelError::invalid_transition(
            format!("apply requires DRY_RUN status, got {status}"),
        )));
    }
    crate::import::identities::require_fresh_run(tx, org_uuid, run_id).await?;
    require_row_limit(tx, org_uuid, run_id).await?;
    crate::import::header::validate_run_mapping_profile(tx, org_uuid, run_id).await?;
    if stored_digest.as_deref() != Some(digest) {
        return Err(conflict(
            "dry_run_digest_mismatch",
            "this is not the latest dry run of the run; reload it",
            json!([]),
        ));
    }
    let row_unsettled: Vec<Value> = summary["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| {
            !matches!(
                row["outcome"].as_str(),
                Some("insert" | "update" | "unchanged" | "excluded")
            )
        })
        .map(|row| json!({ "source_key": row["source_key"], "outcome": row["outcome"] }))
        .collect();
    // IMPORT-2: a sheet still waiting for its mapping keeps apply closed too,
    // and (W02) a blocking value nobody mapped on rows the plan would insert.
    let sheet_blockers: Vec<Value> = summary["review"]["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|item| {
            item["blocking"] == true
                && (item["row"].is_null() || item["reason"] == "employment_type_unmapped")
        })
        .map(|item| {
            json!({ "sheet": item["sheet"], "outcome": item["reason"], "value": item["value"] })
        })
        .collect();
    let actionable_rows = summary["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| matches!(row["outcome"].as_str(), Some("insert" | "update")))
        .count();
    // Before go-live the apply takes what is settled and holds the rest: no skip to ask for.
    let skip_unresolved =
        skip_unresolved || crate::import::plan_facts::in_setup(tx, org_uuid).await?;
    let must_refuse = !sheet_blockers.is_empty()
        || (!skip_unresolved && !row_unsettled.is_empty())
        || (skip_unresolved && actionable_rows == 0 && !row_unsettled.is_empty());
    if must_refuse {
        let unsettled: Vec<Value> = row_unsettled.into_iter().chain(sheet_blockers).collect();
        return Err(HrError {
            errors: None,
            status: http::StatusCode::UNPROCESSABLE_ENTITY,
            code: "import_unresolved",
            message: "every row must be resolved or excluded before apply".to_owned(),
            refusals: Some(Box::new(json!(unsettled))),
        });
    }
    let decisions: Decisions = serde_json::from_value(decisions)
        .map_err(|_| HrError::internal("stored import decisions are unreadable"))?;
    // A row left out during setup records the setup code; once the tenant operates that code is no
    // reason, so a dry run made in setup is run again, with a reason for each row left out.
    let setup_code = |e: &console_hr_domain::import::plan::Exclusion| {
        e.reason_code.trim() == crate::import::dry_run::SETUP_ENTRY
    };
    if (decisions.exclusions.values())
        .chain(decisions.group_exclusions.values())
        .any(setup_code)
        && !crate::corrections::in_setup(tx, org_uuid).await?
    {
        return Err(conflict(
            "dry_run_from_setup",
            "the dry run left rows out during setup and operations have started since; run it again",
            json!([]),
        ));
    }
    let RunPlan {
        stored,
        mut plan,
        setup,
        flagged,
        ..
    } = plan_run(tx, org_uuid, run_id, actor, &decisions, vault).await?;
    if plan_digest(&plan)? != digest {
        return Err(conflict(
            "rows_changed_since_preview",
            "the roster changed after the dry run; run it again",
            changed_rows(&summary, &plan),
        ));
    }
    let entities = entity_names(tx, org_uuid, &plan, &setup).await?;
    as_they_stand(tx, org_uuid, &mut plan).await?;
    let rows = batch_rows(&stored, &plan, &entities);
    Ok(Checked::Apply(rows, setup, flagged))
}

impl HrService {
    /// The legacy one-shot workbook import (`POST /employees/import`) is gone
    /// (BW-10 8): it matched people by file position. 410 names the staged
    /// flow instead.
    pub fn import_workbook_gone(&self) -> HrError {
        HrError {
            errors: None,
            status: http::StatusCode::GONE,
            code: "legacy_import_removed",
            message: "use POST /api/v1/employees/import/preview, then dry-run and apply".to_owned(),
            refusals: None,
        }
    }
}

#[cfg(test)]
#[path = "apply_tests.rs"]
mod tests;

//! BW-10 6: the dry run plans every candidate row against the live roster —
//! insert, update with a field diff, unchanged, excluded with a reason, or
//! what is still unresolved — and stores the plan, its digest and the
//! operator's decisions on the run. Nothing is written to `employees`.
use crate::clock::today_kst;
use crate::digest::sha256_hex;
use crate::directory::access_log::import_dry_run_event;
use crate::directory::create::require_assignable_org_unit;
use crate::import::apply_drive::refuse_while_running;
use crate::import::apply_job::{require_row_limit, within_row_limit};
use crate::import::identities;
pub use crate::import::plan_run::{RunPlan, plan_run};
use crate::import::review::{check_import2_decisions, remembered_for_run, review_of};
use crate::import::store::{import_run_for_update, load_candidate_import_rows};
use crate::import::types::{
    CompanyImportSummary, DataImportRunRecord, EmployeeImportDryRunSummary, ImportDryRunRequest,
    SetupCreates, StoredEmployeeImportRow,
};
use crate::lifecycle::title_reason::coded;
use crate::{HrError, HrService};
use console_entity_adapter_postgres::employment_moves::open_workplace_entity;
use console_hr_domain::import::plan::{Decisions, GROUP_ANSWERS, ImportRow, PlannedRow};
use console_hr_domain::import::plan_cells_id::current_people;
use console_hr_domain::import::plan_group::group_key_ok;
use console_hr_domain::import::review::ReviewQueue;
use console_hr_domain::import::summary::{
    auto_mapped, employment_type_empty_rows, not_offered, phone_unstored_rows, unplaced,
};
use console_hr_domain::profile::enums::EmploymentType;
use console_kernel_core::{KernelError, OrgId};
use console_platform_authz::{Feature, Principal};
use console_platform_db::with_audits;
use console_settings_adapter_postgres::validate_reason_in_tx;
use console_settings_domain::code_lists::ReasonDomain;
use serde_json::json;
use sqlx::Postgres;
use std::collections::BTreeMap;
use uuid::Uuid;

/// sha-256 of the planned rows as the dry run returned them.
pub fn plan_digest(rows: &[PlannedRow]) -> Result<String, HrError> {
    let bytes = serde_json::to_vec(rows)
        .map_err(|_| HrError::internal("import plan could not be serialized"))?;
    Ok(sha256_hex(&bytes))
}
/// Every decision names a row of this run; exclusion reasons are BW-07
/// `import_exclude` codes (during setup, where no reason is asked, the setup entry
/// code too); mapped units are ACTIVE units of this tenant, mapped workplaces open
/// ones, mapped employment types known codes.
/// The reason a setup exclusion records: during setup the console asks none.
pub const SETUP_ENTRY: &str = "SETUP_ENTRY";

async fn check_decisions(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: OrgId,
    stored: &[StoredEmployeeImportRow],
    decisions: &Decisions,
) -> Result<(), HrError> {
    let known = |key: &String| stored.iter().any(|row| &row.source_key == key);
    if let Some(key) = decisions
        .identity
        .keys()
        .chain(decisions.exclusions.keys())
        .find(|key| !known(key))
    {
        return Err(HrError::validation(format!(
            "decision names a row that is not in this run: {key}"
        )));
    }
    if let Some(key) = decisions.group_exclusions.keys().find(|k| !group_key_ok(k)) {
        return Err(HrError::validation(format!(
            "a group answer names no row-level reason: {key}"
        )));
    }
    // r3:hire-19: a conflict pattern's answer is one of its own.
    if let Some((key, answer)) = decisions.group_answers.iter().find(|(key, answer)| {
        !GROUP_ANSWERS
            .iter()
            .any(|(k, answers)| k == key && answers.contains(&answer.as_str()))
    }) {
        return Err(HrError::validation(format!(
            "group_answers.{key} cannot be {answer}"
        )));
    }
    let setup = crate::import::plan_facts::in_setup(tx, *org.as_uuid()).await?;
    for exclusion in decisions
        .exclusions
        .values()
        .chain(decisions.group_exclusions.values())
    {
        // The setup code carries no note: one with a note is checked, and refused, as any other code.
        if setup && exclusion.reason_code.trim() == SETUP_ENTRY && exclusion.note.is_none() {
            continue;
        }
        validate_reason_in_tx(
            tx.as_mut(),
            org,
            ReasonDomain::ImportExclude,
            exclusion.reason_code.trim(),
            exclusion.note.as_deref(),
        )
        .await
        .map_err(|error| {
            let code = error.code;
            let mut hr = HrError::from_kernel(error);
            if let Some(code) = code {
                hr.code = code;
            }
            hr
        })?;
    }
    for unit in decisions.unit_map.values().flatten() {
        require_assignable_org_unit(tx, *org.as_uuid(), *unit).await?;
    }
    for workplace in decisions.workplace_map.values().flatten() {
        open_workplace_entity(tx.as_mut(), *org.as_uuid(), *workplace, None)
            .await
            .map_err(coded)?;
    }
    for kind in decisions.employment_type_map.values().flatten() {
        EmploymentType::parse(kind)?;
    }
    crate::import::cells_repair::validate_cell_repairs(stored, &decisions.cells)?;
    check_import2_decisions(stored, decisions)
}
fn summarize(
    run_id: Uuid,
    run: &DataImportRunRecord,
    stored: &[StoredEmployeeImportRow],
    (import_rows, rows): (&[ImportRow], Vec<PlannedRow>),
    decisions: Decisions,
    dry_run_digest: String,
    review: ReviewQueue,
) -> EmployeeImportDryRunSummary {
    let count = |outcome: &str| rows.iter().filter(|row| row.outcome == outcome).count();
    let mut companies = BTreeMap::<String, CompanyImportSummary>::new();
    for (row, plan) in stored.iter().zip(&rows) {
        let entry = companies
            .entry(row.company.clone())
            .or_insert_with(|| CompanyImportSummary {
                company: row.company.clone(),
                ..CompanyImportSummary::default()
            });
        entry.input_rows += 1;
        match plan.outcome {
            "insert" => entry.inserted += 1,
            "update" => entry.updated += 1,
            _ => entry.skipped += 1,
        }
    }
    let on_file = stored
        .iter()
        .zip(&rows)
        .filter(|(_, plan)| matches!(plan.outcome, "update" | "unchanged"));
    let leave_unstored_rows = on_file
        .map(|(row, _)| &row.canonical)
        .filter(|c| {
            [&c.leave_accrued, &c.leave_used, &c.leave_remaining]
                .iter()
                .any(|v| v.is_some())
        })
        .count();
    let inserts = || rows.iter().filter_map(|row| row.new_person.as_ref());
    let bound = inserts().filter(|p| p.org_unit_id.is_some()).count();
    let mut unresolved: Vec<String> = rows
        .iter()
        .filter_map(|row| row.unit_name.clone())
        .collect();
    unresolved.sort();
    unresolved.dedup();
    EmployeeImportDryRunSummary {
        run_id,
        input_rows: usize::try_from(run.input_rows).unwrap_or_default(),
        candidate_rows: usize::try_from(run.candidate_rows).unwrap_or_default(),
        preserved_rows: usize::try_from(run.preserved_rows).unwrap_or_default(),
        insert_candidates: count("insert"),
        update_candidates: count("update"),
        unchanged_rows: count("unchanged"),
        excluded_rows: count("excluded"),
        unsettled_rows: rows.iter().filter(|row| !row.is_settled()).count(),
        companies: companies.into_values().collect(),
        org_unit_bound_rows: bound,
        org_unit_unbound_rows: inserts().count() - bound,
        unresolved_org_units: unresolved,
        auto_mapped: auto_mapped(import_rows, &rows, &decisions),
        employment_type_empty_rows: employment_type_empty_rows(&rows),
        unplaced: unplaced(not_offered(import_rows, &rows, &review)),
        phone_unstored_rows: phone_unstored_rows(&rows),
        leave_unstored_rows,
        dry_run_digest,
        decisions,
        rows,
        review,
        remembered: Vec::new(),
        nameless_rows: Vec::new(),
        setup_creates: None,
    }
}
impl HrService {
    /// Plans the run with the operator's decisions and stores the plan; may
    /// be called again (new decisions, or the roster moved) until apply.
    pub async fn dry_run_import(
        &self,
        principal: Principal,
        run_id: Uuid,
        request: ImportDryRunRequest,
    ) -> Result<EmployeeImportDryRunSummary, HrError> {
        let org = principal.org_id;
        let org_uuid = *org.as_uuid();
        let rrn_vault = self.rrn_vault.clone();
        let summary = with_audits::<_, _, HrError>(&self.pool, org, |tx| {
            Box::pin(async move {
                let run = import_run_for_update(tx, org_uuid, run_id).await?;
                if run.entity_type != "employee_hr" {
                    return Err(HrError::validation(
                        "import run entity_type is not employee_hr",
                    ));
                }
                if run.status != "PREVIEWED" && run.status != "DRY_RUN" {
                    return Err(HrError::from_kernel(KernelError::invalid_transition(
                        format!("cannot dry-run import run in {} status", run.status),
                    )));
                }
                identities::require_fresh_run(tx, org_uuid, run_id).await?;
                refuse_while_running(tx, org_uuid, run_id).await?;
                require_row_limit(tx, org_uuid, run_id).await?;
                crate::import::header::validate_run_mapping_profile(tx, org_uuid, run_id).await?;
                identities::refuse_unsealed_identities(tx, org_uuid, run_id).await?;
                let mut operator = request.decisions;
                if operator.cells.is_empty() {
                    operator.cells =
                        crate::import::cells_repair::load_stored_cell_repairs(tx, org_uuid, run_id)
                            .await?;
                }
                let stored = load_candidate_import_rows(tx, org_uuid, run_id).await?;
                check_decisions(tx, org, &stored, &operator).await?;
                let (decisions, remembered) =
                    remembered_for_run(tx, org_uuid, &stored, &operator).await?;
                let RunPlan {
                    stored,
                    rows: import_rows,
                    plan: rows,
                    answers,
                    setup,
                    ..
                } = plan_run(
                    tx,
                    org_uuid,
                    run_id,
                    principal.user_id,
                    &decisions,
                    rrn_vault.as_deref(),
                )
                .await?;
                // "Still works here" is said after the rows were staged.
                let current = current_people(&import_rows, &decisions, today_kst());
                let current = i64::try_from(current).unwrap_or(i64::MAX);
                within_row_limit(tx, org_uuid, current).await?;
                let digest = plan_digest(&rows)?;
                let review =
                    review_of(tx, org_uuid, run_id, &stored, &import_rows, &rows, &answers).await?;
                let mut summary = summarize(
                    run_id,
                    &run,
                    &stored,
                    (&import_rows, rows),
                    decisions,
                    digest,
                    review,
                );
                summary.remembered = remembered;
                summary.setup_creates = SetupCreates::of(&setup);
                sqlx::query(
                    "UPDATE data_import_runs SET status = 'DRY_RUN', dry_run_summary = $3, \
                            dry_run_digest = $4, dry_run_decisions = $5, updated_at = now(), \
                            planned_by = array_append(array_remove(planned_by, $6), $6) \
                     WHERE org_id = $1 AND id = $2",
                )
                .bind(org_uuid)
                .bind(run_id)
                .bind(json!(&summary))
                .bind(&summary.dry_run_digest)
                .bind(json!(&summary.decisions))
                .bind(principal.user_id.as_uuid())
                .execute(tx.as_mut())
                .await?;
                summary.nameless_rows =
                    crate::import::nameless::nameless_rows(tx, org_uuid, run_id).await?;
                // After the store, for this reader: a changed phone as its mask, whose held line it is,
                // and the changed note for a caller who reads it on the record.
                crate::import::plan_staged::show_phones(tx, (org_uuid, run_id), &mut summary.rows)
                    .await?;
                crate::import::own_lines::say_whose(tx, org, principal.user_id, &mut summary.rows)
                    .await?;
                if crate::authz::authorize_hr_org_wide(&principal, Feature::EmployeeDirectoryManage)
                    .is_ok()
                {
                    crate::import::plan_staged::show_notes(tx, org_uuid, run_id, &mut summary.rows)
                        .await?;
                }
                let event = import_dry_run_event(&principal, run_id, &summary.rows)?;
                Ok((summary, vec![event]))
            })
        })
        .await?;
        metrics::counter!("hr_data_import_runs_total", "stage" => "dry_run").increment(1);
        Ok(summary)
    }
}

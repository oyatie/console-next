//! BW-10 the facts a run is planned against, read in the caller's armed
//! transaction: its candidate rows, the people they may be (by employee number
//! or by name), the ACTIVE units by name, and whether former employees may
//! still be loaded (no payroll period approved yet, W-05).

use std::collections::{BTreeMap, BTreeSet};

use console_entity_adapter_postgres::employment_hire::{open_workplaces, unit_placement};
use console_hr_domain::import::plan::ImportRow;
use serde::Deserialize;
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::import::identities::StagedRowHashes;
use crate::import::types::StoredEmployeeImportRow;
use crate::lifecycle::title_reason::coded;

/// A stored candidate row as the planner reads it; `hashes` are the run's
/// staged resident registration number keyed hashes by `source_key`, `phones`
/// the rows with a staged mobile phone.
pub fn import_row(
    stored: &StoredEmployeeImportRow,
    (hashes, phones): (&BTreeMap<String, StagedRowHashes>, &BTreeSet<String>),
) -> ImportRow {
    let fields = &stored.canonical;
    let text = |value: &Option<String>| {
        value
            .as_deref()
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
    };
    let staged = hashes.get(&stored.source_key);
    ImportRow {
        source_key: stored.source_key.clone(),
        sheet: stored.source_sheet.clone(),
        row: stored.source_row,
        name: stored.name.trim().to_owned(),
        name_key: String::new(),
        company: stored.company.trim().to_owned(),
        company_brn: text(&fields.company_brn),
        employee_number: text(&fields.employee_number),
        hire_date: text(&fields.hire_date),
        exit_date: text(&fields.exit_date),
        exit_day: crate::import::cells_repair::exit_day(stored),
        exit_alone: Deserialize::deserialize(&stored.source_metadata["exit_alone"])
            .unwrap_or_default(),
        birth_date: text(&fields.birth_date),
        org_unit: text(&fields.org_unit),
        job: text(&fields.job),
        position: text(&fields.position),
        workplace: fields.workplace_text().cloned(),
        worksite_name: text(&fields.worksite_name),
        worksite_address: text(&fields.worksite_address),
        employment_type: text(&fields.employment_type),
        status: text(&fields.status),
        leave_start_date: text(&fields.leave_start_date),
        leave_type: text(&fields.leave_type),
        leave_return_date: text(&fields.leave_return_date),
        rrn_hmac: staged.map(|h| h.v1.clone()),
        rrn_hmac_v2: staged.and_then(|h| h.v2.clone()),
        rrn_hmac_v2_candidates: staged.map(|h| h.v2_candidates.clone()).unwrap_or_default(),
        has_phone: phones.contains(&stored.source_key),
        // A number recorded under step-up replaces the file's, and so does its sex, unless the file has a sex cell.
        sex: match staged.filter(|h| h.step_up_recorded) {
            Some(h) if stored.source_metadata["cells"].get("sex").is_none() => {
                h.sex_fallback.clone()
            }
            _ => text(&fields.sex).or_else(|| staged.and_then(|h| h.sex_fallback.clone())),
        },
        contract_end_date: text(&fields.contract_end_date),
        probation_end_date: text(&fields.probation_end_date),
        id_type: {
            let step_up = staged.filter(|h| h.step_up_recorded);
            step_up
                .and_then(|h| h.id_type.clone())
                .or_else(|| text(&fields.id_type))
                .or_else(|| staged.and_then(|h| h.id_type.clone()))
        },
        inferred_id_type: {
            let step_up = staged.filter(|h| h.step_up_recorded);
            step_up
                .and_then(|h| h.inferred_id_type.clone())
                .or_else(|| text(&fields.inferred_id_type))
                .or_else(|| staged.and_then(|h| h.inferred_id_type.clone()))
        },
        has_rrn: staged.is_some(),
        // A number entered under step-up replaces the file's, so the file cell's failure is moot.
        rrn_validation_error: text(&fields.rrn_validation_error)
            .filter(|_| !staged.is_some_and(|h| h.step_up_recorded)),
        file_place: stored.source_metadata["place_source"] == "file",
        // Read against the reference catalogs by the run's plan.
        facts: BTreeMap::new(),
        facts_unread: Vec::new(),
        staged_facts: Vec::new(),
        chosen_unit: None,
        chosen_workplace: None,
    }
}

/// W-05: former employees load as EXITED only before the tenant's first
/// approved (or issued) payroll period.
pub async fn former_load_open(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
) -> Result<bool, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM payroll_draft_runs \
          WHERE org_id = $1 AND status IN ('APPROVED', 'ISSUED'))",
    )
    .bind(org_uuid)
    .fetch_one(tx.as_mut())
    .await?)
}

/// The tenant has not gone live yet.
pub async fn in_setup(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
) -> Result<bool, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM tenant_phase WHERE org_id = $1 AND phase = 'SETUP')",
    )
    .bind(org_uuid)
    .fetch_one(tx.as_mut())
    .await?)
}

/// Unit name → ids, narrowed to the names the rows use (the unit map's own
/// names come from the operator and are checked one by one).
pub fn units_named(
    all: BTreeMap<String, Vec<Uuid>>,
    rows: &[ImportRow],
) -> BTreeMap<String, Vec<Uuid>> {
    all.into_iter()
        .filter(|(name, _)| rows.iter().any(|row| row.org_unit.as_ref() == Some(name)))
        .collect()
}

/// MR-7: where the units the plan may bind sit (unit id → open workplace,
/// itself or an ancestor) and every open workplace by name, through the entity
/// owner.
pub async fn placement_facts(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    units: impl Iterator<Item = Uuid>,
) -> Result<(BTreeMap<Uuid, Uuid>, BTreeMap<String, Vec<Uuid>>), HrError> {
    let mut at = BTreeMap::new();
    for unit in units {
        if let Some(placed) = unit_placement(tx.as_mut(), org_uuid, unit)
            .await
            .map_err(coded)?
        {
            at.insert(unit, placed.workplace_id);
        }
    }
    let mut named = BTreeMap::<String, Vec<Uuid>>::new();
    for (name, id) in open_workplaces(tx.as_mut(), org_uuid)
        .await
        .map_err(coded)?
    {
        named.entry(name).or_default().push(id);
    }
    Ok((at, named))
}

#[path = "plan_people_on_file.rs"]
mod on_file;
pub use on_file::people_for_rows;

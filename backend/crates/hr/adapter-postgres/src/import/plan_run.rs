// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run's candidate rows planned against the live roster, as the dry run and the apply
//! both read them.

use console_hr_domain::import::facts::read_facts;
use console_hr_domain::import::plan::{Decisions, ImportRow, PlanFacts, PlannedRow};
use console_hr_domain::import::plan_rows::plan_rows;
use console_hr_domain::import::rrn_value::RrnVault;
use console_hr_domain::import::setup_org::SetupOrg;
use console_hr_domain::profile::mask::RevealField;
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::clock::today_kst;
use crate::employee_number::facts::numbering;
use crate::import::apply::active_org_units_by_name;
use crate::import::fact_catalogs::fact_catalogs;
use crate::import::identities;
use crate::import::plan_facts::{
    former_load_open, import_row, in_setup, people_for_rows, placement_facts, units_named,
};
use crate::import::store::load_candidate_import_rows;
use crate::import::types::StoredEmployeeImportRow;

/// A run's candidate rows planned against the live roster.
pub struct RunPlan {
    pub stored: Vec<StoredEmployeeImportRow>,
    pub rows: Vec<ImportRow>,
    pub plan: Vec<PlannedRow>,
    /// The operator's decisions with, during setup, the legal entity each row was bound to.
    pub answers: Decisions,
    /// During setup, the legal entities, workplaces and departments the apply creates.
    pub setup: SetupOrg,
}

/// The plan of a run's candidate rows with `decisions`, against the live roster; during
/// setup, against the organisation the file adds to it.
pub async fn plan_run(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    run_id: Uuid,
    decisions: &Decisions,
    vault: Option<&dyn RrnVault>,
) -> Result<RunPlan, HrError> {
    let mut stored = load_candidate_import_rows(tx, org_uuid, run_id).await?;
    crate::import::cells_repair::apply_cell_repairs_to_stored(&mut stored, &decisions.cells);
    let hashes = identities::run_hash_candidates(tx, org_uuid, run_id, vault).await?;
    let phones = crate::import::phones::run_keys(tx, org_uuid, run_id).await?;
    let mut rows: Vec<_> = stored
        .iter()
        .map(|row| import_row(row, (&hashes, &phones)))
        .collect();
    let catalogs = fact_catalogs(tx).await?;
    for (row, source) in rows.iter_mut().zip(&stored) {
        (row.facts, row.facts_unread) = read_facts(&source.canonical.facts, &catalogs);
        crate::import::fact_catalogs::finish_facts(&mut row.facts, &mut row.facts_unread);
    }
    let setup = in_setup(tx, org_uuid).await?;
    if setup {
        super::setup_create::formal_names(&stored, &mut rows);
    }
    let people = people_for_rows(tx, org_uuid, &mut rows).await?;
    let units = units_named(active_org_units_by_name(tx).await?, &rows);
    let unit_paths = crate::import::unit_paths::unit_paths_named(tx, &rows).await?;
    let bindable: Vec<Uuid> = (units.values().chain(unit_paths.values()).flatten())
        .chain(decisions.unit_map.values().flatten())
        .copied()
        .collect();
    let (unit_workplaces, workplaces) = placement_facts(tx, org_uuid, bindable.into_iter()).await?;
    let numbering = numbering(tx, org_uuid).await?;
    let company_workplaces =
        crate::import::company::company_places(tx, org_uuid, decisions).await?;
    let facts = PlanFacts {
        company_workplaces: &company_workplaces,
        people: &people,
        units: &units,
        unit_paths: &unit_paths,
        unit_workplaces: &unit_workplaces,
        workplaces: &workplaces,
        today: today_kst(),
        former_load_open: former_load_open(tx, org_uuid).await?,
        numbering: &numbering,
        setup,
        planned_units: None,
    };
    let (plan, answers, setup) = if facts.setup {
        super::setup_create::plan_setup(tx, &rows, &facts, decisions, run_id).await?
    } else {
        (
            plan_rows(&rows, &facts, decisions),
            decisions.clone(),
            SetupOrg::default(),
        )
    };
    let mut plan = plan;
    // A recorded value the reveal governs (personal email, home address) leaves the plan only as
    // its mask; the rollback takes the value back from the ledger.
    for fact in plan.iter_mut().flat_map(|row| row.facts.iter_mut()) {
        if let (Some(reveal), Some(from)) = (RevealField::from_column(&fact.field), &fact.from) {
            fact.from = Some(reveal.masked(from));
        }
    }
    Ok(RunPlan {
        stored,
        rows,
        plan,
        answers,
        setup,
    })
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run's candidate rows planned against the live roster, as the dry run and the apply
//! both read them.

use std::collections::BTreeMap;

use console_hr_domain::import::detect::known_target;
use console_hr_domain::import::exit_alone;
use console_hr_domain::import::facts::read_facts;
use console_hr_domain::import::names::answer_key;
use console_hr_domain::import::plan::{
    Decisions, Deferred, ImportRow, PLACE_FIELDS, PlanFacts, PlannedRow,
};
use console_hr_domain::import::plan_rows::plan_rows;
use console_hr_domain::import::rrn_value::RrnVault;
use console_hr_domain::import::setup_org::SetupOrg;
use console_kernel_core::{OrgId, UserId};
use console_platform_authz::Feature;
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::clock::today_kst;
use crate::employee_number::facts::numbering;
use crate::import::apply::active_org_units_by_name;
use crate::import::fact_catalogs::fact_catalogs;
use crate::import::identities;
use crate::import::memory::remembered_values;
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
    let staged = crate::import::staged_facts::run_facts(tx, org_uuid, run_id).await?;
    for (row, source) in rows.iter_mut().zip(&stored) {
        (row.facts, row.facts_unread) = read_facts(&source.canonical.facts, &catalogs);
        exit_alone::settle(row, decisions);
        // The staged facts by name: their values never enter the plan.
        row.staged_facts = (staged.get(&source.source_key).into_iter())
            .flat_map(|values| values.keys().cloned())
            .collect();
    }
    let setup = in_setup(tx, org_uuid).await?;
    if setup {
        super::setup_create::formal_names(&stored, &mut rows);
    }
    let before = remembered_values(tx, org_uuid).await?;
    for row in &mut rows {
        let chosen = |text: &Option<String>, answers: &BTreeMap<String, Option<Uuid>>, unit| {
            let key = answer_key(row, text.as_ref()?, unit);
            answers.get(&key).copied().flatten()
        };
        let unit = chosen(&row.org_unit, &before.unit_map, true);
        let workplace = chosen(&row.workplace, &before.workplace_map, false);
        (row.chosen_unit, row.chosen_workplace) = (unit, workplace);
    }
    let people = people_for_rows(tx, org_uuid, &mut rows).await?;
    let units = units_named(active_org_units_by_name(tx).await?, &rows);
    let unit_paths = crate::import::unit_paths::unit_paths_named(tx, &rows).await?;
    let bindable: Vec<Uuid> = (units.values().chain(unit_paths.values()).flatten())
        .chain(decisions.unit_map.values().flatten())
        .copied()
        // The department someone unplaced is in already says where they are.
        .chain(people.iter().filter_map(|p| p.org_unit_id))
        .collect();
    let (unit_workplaces, workplaces) = placement_facts(tx, org_uuid, bindable.into_iter()).await?;
    let numbering = numbering(tx, org_uuid).await?;
    let (company_workplaces, entity_names) =
        crate::import::company::company_places(tx, org_uuid, decisions).await?;
    let facts = PlanFacts {
        company_workplaces: &company_workplaces,
        people: &people,
        units: &units,
        unit_paths: &unit_paths,
        unit_workplaces: &unit_workplaces,
        entity_names: &entity_names,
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
    crate::import::plan_staged::weigh(tx, (org_uuid, run_id), &mut plan, &staged).await?;
    hold_own_record(tx, org_uuid, run_id, &mut plan).await?;
    Ok(RunPlan {
        stored,
        rows,
        plan,
        answers,
        setup,
    })
}

/// The uploader's own record takes no roster fact from the run: an HR act on one's own
/// record is refused (`own_record_guard`), so its facts, and a first place, are held for
/// someone else to correct. The first registration number is recorded as for anyone, and
/// their mobile phone is their own to change.
async fn hold_own_record(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    run_id: Uuid,
    plan: &mut [PlannedRow],
) -> Result<(), HrError> {
    let people: Vec<Uuid> = (plan.iter())
        .filter(|row| {
            !row.facts.is_empty() || !row.staged_facts.is_empty() || row.first_place.is_some()
        })
        .filter_map(|row| row.employee_id)
        .collect();
    if people.is_empty() {
        return Ok(());
    }
    let uploader: Uuid =
        sqlx::query_scalar("SELECT created_by FROM data_import_runs WHERE org_id = $1 AND id = $2")
            .bind(org_uuid)
            .bind(run_id)
            .fetch_one(tx.as_mut())
            .await?;
    let decisions = crate::own_record::own_record_decisions_many(
        tx,
        OrgId::from_uuid(org_uuid),
        UserId::from_uuid(uploader),
        &people,
        Feature::EmployeeDirectoryManage,
    )
    .await?;
    for row in plan.iter_mut() {
        let own = row.employee_id.and_then(|id| decisions.get(&id));
        if own.is_none_or(|own| *own == crate::own_record::OwnRecord::NotOwn) {
            continue;
        }
        let mut held: Vec<_> = (row.facts.drain(..))
            .map(|fact| (fact.field, fact.from, Some(fact.to)))
            .collect();
        for field in std::mem::take(&mut row.staged_facts) {
            match field.as_str() {
                "rrn" => row.staged_facts.push(field),
                "phone" => row.staged_kept.push(field),
                // Named without either side: it is never sent to the page.
                _ => held.push((field, None, None)),
            }
        }
        if row.first_place.take().is_some() {
            let (place, diff): (Vec<_>, Vec<_>) =
                (row.diff.drain(..)).partition(|change| PLACE_FIELDS.contains(&change.field));
            row.diff = diff;
            held.extend((place.into_iter()).map(|c| (c.field.to_owned(), c.from, Some(c.to))));
        }
        row.deferred
            .extend(held.into_iter().filter_map(|(field, from, to)| {
                Some(Deferred {
                    field: known_target(&field)?,
                    from,
                    to,
                    route: "own_record",
                })
            }));
        if row.outcome == "update" && row.diff.is_empty() && row.staged_facts.is_empty() {
            row.outcome = "unchanged";
        }
    }
    Ok(())
}

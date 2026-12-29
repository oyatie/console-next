// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run's candidate rows planned against the live roster, as the dry run and the apply
//! both read them.

use std::collections::{BTreeMap, BTreeSet};

use console_hr_domain::import::facts::read_facts;
use console_hr_domain::import::names::answer_key;
use console_hr_domain::import::plan::{Decisions, ImportRow, OnFile, PlanFacts, PlannedRow};
use console_hr_domain::import::plan_rows::plan_rows;
use console_hr_domain::import::rrn_value::RrnVault;
use console_hr_domain::import::setup_org::SetupOrg;
use console_kernel_core::{OrgId, UserId};
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::clock::today_kst;
use crate::employee_number::facts::numbering;
use crate::import::apply::active_org_units_by_name;
use crate::import::apply_rows::number_alone;
use crate::import::fact_catalogs::fact_catalogs;
use crate::import::identities;
use crate::import::memory::remembered_values;
use crate::import::own_lines::{OwnLines, makers, own_lines};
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
    /// Lines on the own record of a sole-holder operations account, with that account.
    pub flagged: Vec<(UserId, Uuid)>,
}

/// The plan of a run's candidate rows with `decisions`, as far as `actor` may write it,
/// against the live roster; during setup, against the organisation the file adds to it.
pub async fn plan_run(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    run_id: Uuid,
    actor: UserId,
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
    let numbered: BTreeSet<Uuid> = (people.iter())
        .filter(|person| person.rrn_hmac.is_some() || person.rrn_hmac_v2.is_some())
        .map(|person| person.id)
        .collect();
    let brings_number: BTreeSet<String> = (rows.iter().zip(&plan))
        .filter(|(row, plan)| {
            row.has_rrn && plan.employee_id.is_some_and(|id| !numbered.contains(&id))
        })
        .map(|(_, plan)| plan.source_key.clone())
        .collect();
    let who = (OrgId::from_uuid(org_uuid), run_id, actor);
    let twins = second_records(&rows, &plan, &people);
    let flagged = leave_own_records(tx, who, &mut plan, (&brings_number, &twins)).await?;
    for row in plan.iter_mut().filter(|row| number_alone(row)) {
        row.observed = None;
    }
    Ok(RunPlan {
        stored,
        rows,
        plan,
        answers,
        setup,
        flagged,
    })
}

/// The people on file a new person's line names again: the same name and date of birth, by the line's key. A line
/// whose employee number nobody has asks whether it is one of them; about their own record nobody is asked, unless the
/// name is all that agrees: that may well be a colleague.
fn second_records<'a>(
    rows: &[ImportRow],
    plan: &[PlannedRow],
    people: &'a [OnFile],
) -> BTreeMap<String, Vec<&'a OnFile>> {
    let same = |row: &ImportRow, planned: &PlannedRow| -> Vec<&'a OnFile> {
        let born = planned
            .new_person
            .as_ref()
            .and_then(|new| new.birth_date.clone());
        (people.iter())
            .filter(|person| person.name_key == row.name_key)
            .filter(|person| match planned.outcome {
                "insert" => born.is_some() && person.birth_date.map(|on| on.to_string()) == born,
                _ => (planned.candidates.iter()).any(|asked| {
                    asked.employee_id == person.id && asked.basis == "name_birth_date"
                }),
            })
            .collect()
    };
    (rows.iter().zip(plan))
        .filter(|(row, planned)| match planned.outcome {
            "insert" => true,
            "unresolved_identity" => row.employee_number.is_some(),
            _ => false,
        })
        .map(|(row, planned)| (planned.source_key.clone(), same(row, planned)))
        .filter(|(_, people)| !people.is_empty())
        .collect()
}

/// The lines on the own record of whoever uploaded, planned or applies the run are left to somebody
/// else, as [`crate::own_record::own_record_guard`] refuses them the same change on the record; so is
/// a line that would register them a second time. The operations account that is the only holder
/// passes there and here: its lines are returned, for the apply to flag.
async fn leave_own_records(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, run_id, actor): (OrgId, Uuid, UserId),
    plan: &mut [PlannedRow],
    (brings_number, twins): (&BTreeSet<String>, &BTreeMap<String, Vec<&OnFile>>),
) -> Result<Vec<(UserId, Uuid)>, HrError> {
    let brings = |row: &PlannedRow| brings_number.contains(&row.source_key);
    let writes = |row: &PlannedRow| row.outcome == "update" || brings(row);
    let changed = |keep: &dyn Fn(&PlannedRow) -> bool| -> Vec<Uuid> {
        let rows = plan.iter().filter(|row| keep(row));
        rows.filter_map(|row| row.employee_id).collect()
    };
    let again = || twins.values().flatten().map(|person| person.id);
    let mut named = changed(&|row| writes(row) || !row.deferred.is_empty());
    named.extend(again());
    if named.is_empty() {
        return Ok(Vec::new());
    }
    let mut written = changed(&writes);
    written.extend(again());
    let who = makers(tx, org, run_id, actor).await?;
    let OwnLines { left, mut passed } = own_lines(tx, org, who, &named).await?;
    for row in plan.iter_mut() {
        if row.employee_id.is_some_and(|id| left.contains(&id)) {
            row.leave_to_another(brings(row));
        }
        let own = twins.get(&row.source_key).into_iter().flatten();
        if let Some(person) = own.copied().find(|person| left.contains(&person.id)) {
            row.names_again(person);
        }
    }
    passed.retain(|(_, employee)| written.contains(employee));
    Ok(passed)
}

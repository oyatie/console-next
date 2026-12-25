//! IMPORT-2: the dry run's decisions beyond BW-10 — checking the new maps,
//! filling unanswered ones from the tenant's memory (only for texts this run
//! has, only records still usable), and the "needs review" queue of the plan.

use std::collections::{BTreeMap, BTreeSet};

use console_entity_adapter_postgres::employment_hire::open_workplaces;
use console_entity_adapter_postgres::employment_moves::open_workplace_entity;
use console_hr_domain::import::company_review::company_key;
use console_hr_domain::import::names::{answer_key, org_name_key, with_candidates};
use console_hr_domain::import::normalize::known_code;
use console_hr_domain::import::plan::{Decisions, ImportRow, PlannedRow};
use console_hr_domain::import::review::{ReviewQueue, review_queue};
use console_hr_domain::import::unit_path::path_key;
use serde_json::Value;
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::directory::create::require_assignable_org_unit;
use crate::import::apply::active_org_units_by_name;
use crate::import::memory::{merge, remembered_values};
use crate::import::plan_facts::import_row;
use crate::import::preview::notes_from;
use crate::import::types::{RememberedEntry, StoredEmployeeImportRow};
use crate::import::unit_paths::unit_paths_named;
use crate::lifecycle::title_reason::coded;

type Tx<'a, 'b> = &'a mut sqlx::Transaction<'b, Postgres>;

/// The first day a person's first placement at a workplace may start: its opening, except that
/// during setup an opening nobody entered binds no one.
const ADMITS_FROM: &str = "SELECT entity_workplace_admits_from($1)";

/// The status, leave-type and employee number answers name known codes and
/// rows.
///
/// # Errors
/// 400 for an unknown code, an employee number answer for a row not in the
/// run, or a blank / overlong employee number.
pub fn check_import2_decisions(
    stored: &[StoredEmployeeImportRow],
    decisions: &Decisions,
) -> Result<(), HrError> {
    if let Some(code) = decisions
        .status_map
        .values()
        .find(|code| known_code("status", code).is_none())
    {
        return Err(HrError::validation(format!("unknown status code: {code}")));
    }
    if let Some(code) = decisions
        .leave_type_map
        .values()
        .find(|code| known_code("leave_type", code).is_none())
    {
        return Err(HrError::validation(format!("unknown leave type: {code}")));
    }
    for (key, number) in &decisions.employee_numbers {
        if !stored.iter().any(|row| &row.source_key == key) {
            return Err(HrError::validation(format!(
                "decision names a row that is not in this run: {key}"
            )));
        }
        let number = number.trim();
        if number.is_empty() || number.chars().count() > 40 {
            return Err(HrError::validation(
                "a 사번 answer is blank or longer than 40",
            ));
        }
    }
    Ok(())
}

/// The operator's decisions with the remembered answers for this run's
/// texts that the operator did not give.
pub async fn remembered_for_run(
    tx: Tx<'_, '_>,
    org: Uuid,
    stored: &[StoredEmployeeImportRow],
    operator: &Decisions,
) -> Result<(Decisions, Vec<RememberedEntry>), HrError> {
    let texts = |pick: fn(&StoredEmployeeImportRow) -> Option<&String>| -> BTreeSet<String> {
        stored.iter().filter_map(pick).cloned().collect()
    };
    // A remembered answer is kept under the text alone, so it is recalled only for a row whose
    // answer key is that text: one that names no legal entity (nor, for a department, a
    // workplace). It never places a legal entity's people, whichever entity it was given for.
    let rows: Vec<ImportRow> = stored
        .iter()
        .map(|row| import_row(row, (&BTreeMap::new(), &BTreeSet::new())))
        .collect();
    let bare = |unit: bool| -> BTreeSet<String> {
        rows.iter()
            .filter_map(|row| {
                let text = if unit { &row.org_unit } else { &row.workplace };
                text.as_ref()
                    .filter(|text| answer_key(row, text, unit) == **text)
                    .cloned()
            })
            .collect()
    };
    let units = bare(true);
    let places = bare(false);
    let kinds = texts(|r| r.canonical.employment_type.as_ref());
    let statuses = texts(|r| r.canonical.status.as_ref());
    let mut leaves = texts(|r| r.canonical.leave_type.as_ref());
    leaves.insert(String::new());
    let mut memory = remembered_values(tx, org).await?;
    memory.unit_map.retain(|k, _| units.contains(k));
    memory.workplace_map.retain(|k, _| places.contains(k));
    only_unnamed(tx, org, &rows, &mut memory).await?;
    memory.employment_type_map.retain(|k, _| kinds.contains(k));
    memory.status_map.retain(|k, _| statuses.contains(k));
    memory.leave_type_map.retain(|k, _| leaves.contains(k));
    // A company answer is keyed by the company as the plan reads it, formal name included.
    let mut named = rows;
    if crate::import::plan_facts::in_setup(tx, org).await? {
        crate::import::setup_create::formal_names(stored, &mut named);
    }
    let companies: BTreeSet<String> = named.iter().map(company_key).collect();
    memory.company_map.retain(|k, _| companies.contains(k));
    let mut usable = BTreeMap::new();
    for (text, id) in std::mem::take(&mut memory.unit_map) {
        let ok = match id {
            Some(unit) => require_assignable_org_unit(tx, org, unit).await.is_ok(),
            None => true,
        };
        if ok {
            usable.insert(text, id);
        }
    }
    memory.unit_map = usable;
    let mut usable = BTreeMap::new();
    for (text, id) in std::mem::take(&mut memory.workplace_map) {
        let ok = match id {
            Some(place) => open_workplace_entity(tx.as_mut(), org, place, None)
                .await
                .is_ok(),
            None => true,
        };
        if ok {
            usable.insert(text, id);
        }
    }
    memory.workplace_map = usable;
    // Only a legal entity the certificate check still takes: a remembered draft or one since closed
    // is asked again, never sent to the check that would refuse the whole dry run.
    if !memory.company_map.is_empty() {
        let confirmed = console_entity_adapter_postgres::name_evidence::company_candidates(tx, org)
            .await
            .map_err(|e| HrError::internal(e.to_string()))?;
        memory
            .company_map
            .retain(|_, id| id.is_some_and(|id| confirmed.iter().any(|c| c.workplace_id == id)));
    }
    let (merged, used) = merge(operator, memory);
    let used = used
        .into_iter()
        .map(|(decision, key)| RememberedEntry { decision, key })
        .collect();
    Ok((merged, used))
}

/// What a text means today goes first: an answer is recalled only while no department or
/// workplace bears the text, or when it says which of those that do, or that none of several is
/// meant ("leave unplaced").
async fn only_unnamed(
    tx: Tx<'_, '_>,
    org: Uuid,
    rows: &[ImportRow],
    memory: &mut Decisions,
) -> Result<(), HrError> {
    let stands = |id: &Option<Uuid>, bearing: &[Uuid]| {
        bearing.is_empty() || id.map_or(bearing.len() > 1, |id| bearing.contains(&id))
    };
    if !memory.unit_map.is_empty() {
        let units = active_org_units_by_name(tx).await?;
        let paths = unit_paths_named(tx, rows).await?;
        memory.unit_map.retain(|text, id| {
            let path = || paths.get(&path_key(text)?);
            (units.get(text).or_else(path)).is_none_or(|bearing| stands(id, bearing))
        });
    }
    if !memory.workplace_map.is_empty() {
        let open = open_workplaces(tx.as_mut(), org).await.map_err(coded)?;
        memory.workplace_map.retain(|text, id| {
            let key = org_name_key(text);
            let named = open.iter().filter(|(name, _)| org_name_key(name) == key);
            stands(id, &named.map(|(_, id)| *id).collect::<Vec<_>>())
        });
    }
    Ok(())
}

/// The queue of the planned run: its parse notes plus the plan's items.
pub async fn review_of(
    tx: Tx<'_, '_>,
    org: Uuid,
    run: Uuid,
    stored: &[StoredEmployeeImportRow],
    rows: &[ImportRow],
    plans: &[PlannedRow],
    decisions: &Decisions,
) -> Result<ReviewQueue, HrError> {
    let profile: Value = sqlx::query_scalar(
        "SELECT mapping_profile FROM data_import_runs WHERE org_id = $1 AND id = $2",
    )
    .bind(org)
    .bind(run)
    .fetch_one(tx.as_mut())
    .await?;
    let cells: BTreeMap<&str, &Value> = stored
        .iter()
        .map(|row| (row.source_key.as_str(), &row.source_metadata["cells"]))
        .collect();
    let cell = |key: &str, field: &str| {
        cells
            .get(key)
            .and_then(|c| c[field].as_str())
            .map(ToOwned::to_owned)
    };
    let mut queue = review_queue(rows, plans, &notes_from(&profile), &cell);
    console_hr_domain::import::company_review::append_company_review(
        &mut queue, rows, plans, decisions, &cell,
    );
    // During setup an opening date is backfill: one note per workplace, not one per person.
    let setting_up = crate::import::plan_facts::in_setup(tx, org).await?;
    let mut noted = std::collections::HashSet::new();
    // One read per workplace, not one per person.
    let mut opens = std::collections::HashMap::<Uuid, Option<time::Date>>::new();
    for plan in plans {
        let Some(person) = &plan.new_person else {
            continue;
        };
        let Some(workplace) = person.workplace_id else {
            continue;
        };
        if setting_up && noted.contains(&workplace) {
            continue;
        }
        // During setup an opening nobody entered (a draft's placeholder, or the day the record was
        // saved) places people from their hire date: none to note.
        let opened = match opens.get(&workplace) {
            Some(opened) => *opened,
            None => {
                let opened: Option<time::Date> = sqlx::query_scalar(ADMITS_FROM)
                    .bind(workplace)
                    .fetch_optional(tx.as_mut())
                    .await?
                    .flatten();
                *opens.entry(workplace).or_insert(opened)
            }
        };
        // An undated person is placed from the day of the apply, as the settle does.
        let hire = person
            .hire_date
            .as_deref()
            .map(console_hr_domain::text::parse_yyyy_mm_dd)
            .transpose()?
            .unwrap_or_else(crate::clock::today_kst);
        if let Some(opened) = opened.filter(|opened| hire < *opened) {
            noted.insert(workplace);
            queue
                .items
                .push(console_hr_domain::import::review::ReviewItem {
                    source_column: None,
                    id: format!("{}#workplace_not_open_on_date", plan.source_key),
                    reason: "workplace_not_open_on_date",
                    blocking: false,
                    sheet: plan.sheet.clone(),
                    row: Some(plan.row),
                    cell: cell(&plan.source_key, "hire_date"),
                    field: Some("hire_date"),
                    value: Some(opened.to_string()),
                    rows: 1,
                    resolution: None,
                    candidates: vec![],
                    expected_format: None,
                    workplace_id: None,
                });
        }
    }
    queue.count = queue.items.len();
    let confirmed = console_entity_adapter_postgres::name_evidence::company_candidates(tx, org)
        .await
        .map_err(|e| HrError::internal(e.to_string()))?;
    for item in &mut queue.items {
        let company = item.reason == "company_unconfirmed";
        let heading = match item.field {
            _ if company => "company_column",
            // A date typed for the person is read as this column's are, so the box names it.
            Some("exit_date") if item.resolution.is_some() => "exit_day_after",
            _ => continue,
        };
        let row = rows
            .iter()
            .find(|r| r.sheet == item.sheet && Some(r.row) == item.row);
        item.source_column = row
            .and_then(|r| stored.iter().find(|s| s.source_key == r.source_key))
            .and_then(|s| s.source_metadata[heading].as_str())
            .map(str::to_owned);
        if let Some(row) = row.filter(|_| company) {
            item.candidates = super::company::proposals(row, &confirmed);
        }
    }
    // W03: every unit and workplace of the tenant, not only the names the rows used.
    let units = active_org_units_by_name(tx).await?;
    let mut workplaces = BTreeMap::<String, Vec<Uuid>>::new();
    for (name, id) in open_workplaces(tx.as_mut(), org).await.map_err(coded)? {
        workplaces.entry(name).or_default().push(id);
    }
    // Before go-live a row nobody settled is held and the rest apply: it keeps nothing closed,
    // unless nothing would apply, which is asked about as after go-live.
    let applies = plans.iter().any(writes);
    if applies && crate::import::plan_facts::in_setup(tx, org).await? {
        for item in queue.items.iter_mut().filter(|item| item.row.is_some()) {
            item.blocking = false;
        }
        for group in &mut queue.groups {
            group.blocking = false;
        }
    }
    super::review_place::place_review(
        &mut queue,
        (rows, plans),
        decisions,
        &confirmed,
        &workplaces,
        &cell,
    );
    with_candidates(&mut queue, &units, &workplaces);
    Ok(queue)
}

/// A row the apply writes (a new person or a change to one on file).
fn writes(plan: &PlannedRow) -> bool {
    matches!(plan.outcome, "insert" | "update")
}

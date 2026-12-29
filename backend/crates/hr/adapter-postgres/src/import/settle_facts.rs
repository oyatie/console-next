//! MR-7: what an applied run records beyond the employee rows the leave
//! command wrote, from the plan the operator saw (the stored dry run, which
//! the apply re-planned and digest-checked):
//!
//! - every person the run inserted gets the employment profile when the file
//!   gave an employment type, a contract end or a probation end, and a current
//!   one is placed at their workplace (the first legal entity and workplace
//!   assignment, through the entity owner) unless unplaced; so is a person on
//!   file nobody had placed whose place the file fills in, and their head takes it;
//! - every change the run made to a person on file is a row of the BW-18
//!   correction ledger naming the run; an employment type, a contract end or a
//!   probation end creates the profile of a person who has none, and the type
//!   fills one that is without it.
//!
//! Each write is skipped when already there, so a replayed settle (a second
//! apply, or one after a failure here) completes the run without doubling.

use std::collections::BTreeMap;

use console_entity_adapter_postgres::employment_hire::hire_all_in_tx;
use console_hr_domain::import::{plan::PLACE_FIELDS, setup_org::SetupOrg};
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_ontology_canonical_adapter_postgres::employment::{PlaceHead, write_place_heads_in_tx};
use serde_json::{Value, json};
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::clock::today_kst;
use crate::import::settle_profile;
use crate::lifecycle::title_reason::coded;

/// The ledger reason of a change an import applied.
const IMPORT_REASON: &str = "IMPORT_APPLY";

/// What the settle wrote, for the run's audit row.
#[derive(Debug, Default)]
pub struct Recorded {
    pub profiles: usize,
    pub placed: usize,
    pub ledgered: usize,
}

impl Recorded {
    pub fn any(&self) -> bool {
        self.profiles + self.placed + self.ledgered > 0
    }
}

/// Each new person's sex as their first worker register record,
/// with its ledger row naming the run (once: a replayed settle writes nothing
/// new). One statement per step for the whole chunk, not per person.
async fn first_sexes(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor, run): (Uuid, Uuid, Uuid),
    people: &[(Uuid, &str)],
) -> Result<usize, HrError> {
    if people.is_empty() {
        return Ok(0);
    }
    let (employees, sexes): (Vec<Uuid>, Vec<&str>) = people.iter().copied().unzip();
    let created: Vec<(Uuid, String)> = sqlx::query_as(
        "INSERT INTO employee_register_facts (org_id, employee_id, sex) \
         SELECT $1, p.employee, p.sex FROM unnest($2::UUID[], $3::TEXT[]) AS p(employee, sex) \
         ON CONFLICT (org_id, employee_id) DO NOTHING RETURNING employee_id, sex",
    )
    .bind(org)
    .bind(&employees)
    .bind(&sexes)
    .fetch_all(tx.as_mut())
    .await?;
    let facts: Vec<(Uuid, Uuid)> = created.iter().map(|(e, _)| (*e, *e)).collect();
    super::effects::record_all(tx, org, run, "register_fact", &facts).await?;
    let (employees, sexes): (Vec<Uuid>, Vec<String>) = created.into_iter().unzip();
    let ledgered: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "INSERT INTO employee_corrections (org_id, employee_id, field, old_value, new_value, \
           reason_code, corrected_by, import_run_id) \
         SELECT $1, p.employee, 'sex', NULL, to_jsonb(p.sex), $4, $5, $6 \
         FROM unnest($2::UUID[], $3::TEXT[]) AS p(employee, sex) \
         ON CONFLICT (org_id, import_run_id, employee_id, field, reason_code) \
         WHERE import_run_id IS NOT NULL DO NOTHING RETURNING employee_id, id",
    )
    .bind(org)
    .bind(&employees)
    .bind(&sexes)
    .bind(IMPORT_REASON)
    .bind(actor)
    .bind(run)
    .fetch_all(tx.as_mut())
    .await?;
    super::effects::record_all(tx, org, run, "ledger", &ledgered).await?;
    Ok(ledgered.len())
}

/// One ledger row per changed field, once per run.
async fn ledger(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    actor: Uuid,
    run: Uuid,
    employee: Uuid,
    change: &Value,
) -> Result<bool, HrError> {
    let inserted: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO employee_corrections (org_id, employee_id, field, old_value, new_value, \
           reason_code, corrected_by, import_run_id) VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
         ON CONFLICT (org_id, import_run_id, employee_id, field, reason_code) \
         WHERE import_run_id IS NOT NULL DO NOTHING RETURNING id",
    )
    .bind(org)
    .bind(employee)
    .bind(change["field"].as_str())
    .bind(Some(&change["from"]).filter(|from| !from.is_null()))
    .bind(&change["to"])
    .bind(IMPORT_REASON)
    .bind(actor)
    .bind(run)
    .fetch_optional(tx.as_mut())
    .await?;
    if let Some(id) = inserted {
        super::effects::record(tx, org, run, employee, "ledger", id).await?;
    }
    Ok(inserted.is_some())
}

/// The first assignment of each current person the plan placed who has none
/// yet, in one write, with its `placed` effect; how many were placed. A
/// workplace closed after the apply re-planned (which re-checks it) leaves its
/// people unplaced rather than a settle that can never finish. The place of a
/// person on file (`first`) is also written on their head, which an insert has
/// already.
async fn place(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor, run): (Uuid, Uuid, Uuid),
    people: &[(Uuid, &Value)],
    first: &[(Uuid, &Value)],
) -> Result<usize, HrError> {
    let mut hires = Vec::with_capacity(people.len());
    for (employee, person) in people.iter().chain(first) {
        let workplace = Uuid::parse_str(person["workplace_id"].as_str().unwrap_or_default())
            .map_err(|_| HrError::internal("stored import plan has a malformed workplace id"))?;
        // Without a hire date the placement starts on the day of the apply, as the
        // employment the settle opens does; the date stays flagged until filled in.
        let hire = match person["hire_date"].as_str() {
            Some(day) => parse_yyyy_mm_dd(day)?,
            None => today_kst(),
        };
        hires.push((*employee, workplace, hire));
    }
    let assigned = hire_all_in_tx(tx.as_mut(), org, actor, &hires)
        .await
        .map_err(coded)?;
    super::effects::record_all(tx, org, run, "placed", &assigned).await?;
    let placed: BTreeMap<Uuid, Uuid> = hires.iter().map(|h| (h.0, h.1)).collect();
    let (mut names, mut heads) = (BTreeMap::new(), Vec::new());
    for (employee, place) in first {
        // Placed by an earlier settle of this run: the head has it.
        if !assigned.iter().any(|(id, _)| id == employee) {
            continue;
        }
        let company = match (place["first_entity"].as_bool(), placed.get(employee)) {
            (Some(true), Some(at)) => {
                if !names.contains_key(at) {
                    let setup = SetupOrg::default();
                    let name = super::company::entity_name(tx, org, *at, &setup).await?;
                    names.insert(*at, name);
                }
                names.get(at).cloned()
            }
            _ => None,
        };
        let text = |key: &str| place[key].as_str().map(str::to_owned);
        let unit = place["org_unit_id"].as_str().and_then(|id| id.parse().ok());
        heads.push(PlaceHead {
            employee_id: *employee,
            company,
            department: unit.map(|unit: Uuid| (Some(unit), text("org_unit"))),
            unresolved: text("unresolved_org_unit"),
        });
    }
    write_place_heads_in_tx(tx, org, &heads).await?;
    Ok(assigned.len())
}

/// Records the profile, placement and ledger rows of the rows `keys` of an
/// applied run (W11: one settle chunk).
pub async fn record_import_facts(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    actor: Uuid,
    run: Uuid,
    keys: &[String],
) -> Result<Recorded, HrError> {
    let rows: Vec<(String, Uuid, String, Value)> = sqlx::query_as(
        "SELECT s.source_key, s.employee_id, s.outcome, plan.row FROM import_run_row_snapshots s \
         JOIN data_import_runs r ON r.org_id = s.org_id AND r.id = s.run_id \
         CROSS JOIN LATERAL jsonb_array_elements(r.dry_run_summary->'rows') plan(row) \
         WHERE s.org_id = $1 AND s.run_id = $2 AND plan.row->>'source_key' = s.source_key \
           AND s.source_key = ANY($3) \
         ORDER BY s.source_key",
    )
    .bind(org)
    .bind(run)
    .bind(keys)
    .fetch_all(tx.as_mut())
    .await?;
    // W12: the staged mobile phones of these rows, taken (deleted) as they are stored.
    let phones = crate::import::phones::take(tx, org, run, keys).await?;
    // The staged home address, personal email and note of these rows, taken (deleted) as
    // they are recorded; a held or refused row's are taken and never written.
    let mut staged = crate::import::staged_facts::take(tx, org, run, keys).await?;
    // A person on file takes the phone the plan names as they take a staged fact.
    for (source_key, _, outcome, _) in &rows {
        if outcome != "INSERTED"
            && let Some(phone) = phones.get(source_key)
        {
            staged.insert((source_key.clone(), "phone".into()), phone.clone());
        }
    }
    let mut recorded = Recorded::default();
    let (mut placing, mut first_places) = (Vec::new(), Vec::new());
    let mut sexes = Vec::new();
    let mut with_facts = Vec::new();
    let (mut created, mut changed) = (Vec::new(), Vec::new());
    for (source_key, employee, outcome, row) in &rows {
        let phone = phones.get(source_key).map(String::as_str);
        let who = (org, actor, *employee);
        let key = format!("import:{run}:{source_key}");
        let facts = recordable(row, source_key, &staged);
        let dated = facts.iter().any(|(field, ..)| field.ends_with("_end_date"));
        if !facts.is_empty() {
            with_facts.push((*employee, facts));
        }
        if outcome == "INSERTED" {
            let person = &row["new_person"];
            if settle_profile::first(tx, who, (phone, person), &key).await? {
                created.push((*employee, *employee));
            }
            if let Some(sex) = person["sex"].as_str() {
                sexes.push((*employee, sex));
            }
            if person["workplace_id"].is_string() && person["status"] != "EXITED" {
                placing.push((*employee, person));
            }
            continue;
        }
        if row["first_place"].is_object() {
            first_places.push((*employee, &row["first_place"]));
        }
        let changes = (row["diff"].as_array().into_iter().flatten()).filter(|c| {
            c["field"]
                .as_str()
                .is_none_or(|f| !PLACE_FIELDS.contains(&f))
        });
        for change in changes {
            if change["field"] == "employment_type"
                && let Some(kind) = change["to"].as_str()
            {
                if settle_profile::create(tx, who, Some(kind), (None, &Value::Null), &key).await? {
                    created.push((*employee, *employee));
                } else if !settle_profile::fill_type(tx, who, kind).await? {
                    continue;
                }
            }
            if ledger(tx, org, actor, run, *employee, change).await? {
                recorded.ledgered += 1;
                changed.push(*employee);
            }
        }
        // The two dates need a profile too, as a new person's do.
        if dated && settle_profile::create(tx, who, None, (None, &Value::Null), &key).await? {
            created.push((*employee, *employee));
        }
    }
    recorded.ledgered += first_sexes(tx, (org, actor, run), &sexes).await?;
    // After the first register records: a fact write creates the register row the sex insert keys on.
    for (employee, facts) in with_facts {
        let ledgered = record_facts(tx, (org, actor, run), employee, &facts).await?;
        if ledgered > 0 {
            recorded.ledgered += ledgered;
            changed.push(employee);
        }
    }
    // With what the facts wrote on them: an undo compares each profile with this.
    super::effects::record_all(tx, org, run, "profile_created", &created).await?;
    recorded.profiles = created.len();
    // The screen judges a lost race by the ledger: the version is the time of these rows.
    console_ontology_canonical_adapter_postgres::employee_facts::touch_employees(tx, org, &changed)
        .await?;
    crate::corrections::ledger_other_records(tx, org, &changed).await?;
    recorded.placed = place(tx, (org, actor, run), &placing, &first_places).await?;
    Ok(recorded)
}

/// The audit snapshot of [`Recorded`].
pub fn recorded_json(recorded: &Recorded) -> Value {
    json!({
        "profiles_created": recorded.profiles,
        "placed": recorded.placed,
        "corrections_recorded": recorded.ledgered,
    })
}

#[path = "settle_person_facts.rs"]
mod person_facts;
use person_facts::{record_facts, recordable};

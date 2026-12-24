//! MR-7: what an applied run records beyond the employee rows the leave
//! command wrote, from the plan the operator saw (the stored dry run, which
//! the apply re-planned and digest-checked):
//!
//! - every person the run inserted gets the employment profile when the file
//!   gave an employment type, and a current one is placed at their workplace
//!   (the first legal entity and workplace assignment, through the entity
//!   owner) unless unplaced; so is a person on file nobody had placed whose
//!   place the file fills in, and their head takes it;
//! - every change the run made to a person on file is a row of the BW-18
//!   correction ledger naming the run, and an employment type the person had
//!   none of creates their profile or fills the one they have.
//!
//! Each write is skipped when already there, so a replayed settle (a second
//! apply, or one after a failure here) completes the run without doubling.

use std::collections::BTreeMap;

use console_entity_adapter_postgres::employment_hire::hire_all_in_tx;
use console_hr_domain::import::{facts::STAGED_FACTS, plan::PLACE_FIELDS, setup_org::SetupOrg};
use console_hr_domain::text::parse_yyyy_mm_dd;
use console_ontology_canonical_adapter_postgres::employment::{PlaceHead, write_place_heads_in_tx};
use serde_json::{Value, json};
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::clock::today_kst;
use crate::corrections::{PROFILE_FIELDS, read_employee, update_profile_in_tx};
use crate::digest::sha256_hex;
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

/// The profile from the employment type, the file's mobile phone (W12; pay
/// unknown) and its contract end date and probation end date (r3:hire-16);
/// `true` when it was created now.
async fn profile(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor, employee): (Uuid, Uuid, Uuid),
    kind: &str,
    (phone, person): (Option<&str>, &Value),
    key: &str,
) -> Result<bool, HrError> {
    let done = sqlx::query(
        "INSERT INTO employee_employment_profiles \
           (employee_id, org_id, employment_type, idempotency_key, request_hash, created_by, \
            phone_e164, contract_end_date, probation_end_date) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8::DATE, $9::DATE) \
         ON CONFLICT (employee_id) DO NOTHING",
    )
    .bind(employee)
    .bind(org)
    .bind(kind)
    .bind(key)
    .bind(sha256_hex(key.as_bytes()))
    .bind(actor)
    .bind(phone)
    .bind(person["contract_end_date"].as_str())
    .bind(person["probation_end_date"].as_str())
    .execute(tx.as_mut())
    .await?;
    Ok(done.rows_affected() == 1)
}

/// A new person's mobile phone with no employment type, so no profile: kept as
/// their phone fact, which needs none (as self-service keeps it). A rollback
/// voids the person, and the void clears the fact with the rest of their history.
async fn phone_fact(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor, employee): (Uuid, Uuid, Uuid),
    phone: &str,
) -> Result<(), HrError> {
    sqlx::query(
        "SELECT console_revise_person_facts($1, console_employee_person($1, $2), \
         jsonb_build_object('phone', $3::text), $4)",
    )
    .bind(org)
    .bind(employee)
    .bind(phone)
    .bind(actor)
    .execute(tx.as_mut())
    .await?;
    Ok(())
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

/// The facts a planned row records (`facts`: `{field, from, to}`), each written to the
/// person's personal facts, register or profile with its ledger row, once per run: a value is
/// written only when its ledger row is new, so a replayed settle changes nothing a later
/// correction made.
async fn record_facts(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor, run): (Uuid, Uuid, Uuid),
    employee: Uuid,
    facts: &[Recordable],
) -> Result<usize, HrError> {
    // The ledger's old value is the record's own, read here.
    let head = read_employee(tx, org, employee).await?;
    let mut ledgered = 0;
    let mut profile = Vec::new();
    for (field, to, staged) in facts {
        let (field, to) = (field.as_str(), to.as_deref());
        let old = head.current(field);
        // An address or email the uploader cannot read is never overwritten: one recorded
        // since the plan stays as it is.
        if *staged && !["register_note", "phone"].contains(&field) && old.is_some() {
            continue;
        }
        let change = json!({
            "field": field,
            "from": crate::corrections::ledger_value(field, old),
            "to": crate::corrections::ledger_value(field, to),
        });
        if !ledger(tx, org, actor, run, employee, &change).await? {
            continue;
        }
        ledgered += 1;
        let item = [(field, to)];
        if PROFILE_FIELDS.contains(&field) {
            profile.push(item[0]);
        } else if field == "emergency_contacts" {
            crate::personal_facts::store::write_imported_contacts(tx, org, employee, actor, to)
                .await?;
        } else if crate::register_facts::is_register_field(field) {
            crate::register_facts::store::write_in_tx(tx, org, employee, &item, actor, None)
                .await?;
        } else {
            crate::personal_facts::store::write_in_tx(tx, org, employee, &item, actor).await?;
        }
    }
    if !profile.is_empty() {
        let who = (org, actor, employee);
        update_profile_in_tx(tx, who, head.profile.is_some(), |name| {
            let (_, to) = profile.iter().find(|(field, _)| *field == name)?;
            Some(to.map(str::to_owned))
        })
        .await?;
    }
    Ok(ledgered)
}

/// A fact to record: its field, its stored form, and whether its value came from the stage.
type Recordable = (String, Option<String>, bool);

/// A planned row's facts to record: the plan's own, and the staged ones it names with their
/// values from the stage (one already taken, or never staged, records nothing).
fn recordable(
    row: &Value,
    source_key: &str,
    staged: &BTreeMap<(String, String), String>,
) -> Vec<Recordable> {
    let planned = (row["facts"].as_array().into_iter().flatten()).filter_map(|fact| {
        let field = fact["field"].as_str()?;
        (!STAGED_FACTS.contains(&field)).then(|| {
            (
                field.to_owned(),
                fact["to"].as_str().map(str::to_owned),
                false,
            )
        })
    });
    let named = row["staged_facts"].as_array().into_iter().flatten();
    let from_stage = named.filter_map(Value::as_str).filter_map(|field| {
        let value = staged.get(&(source_key.to_owned(), field.to_owned()))?;
        Some((field.to_owned(), Some(value.clone()), true))
    });
    planned.chain(from_stage).collect()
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
    for (source_key, employee, outcome, row) in &rows {
        let phone = phones.get(source_key).map(String::as_str);
        let who = (org, actor, *employee);
        let key = format!("import:{run}:{source_key}");
        let facts = recordable(row, source_key, &staged);
        if !facts.is_empty() {
            with_facts.push((*employee, facts));
        }
        if outcome == "INSERTED" {
            let person = &row["new_person"];
            if let Some(kind) = person["employment_type"].as_str()
                && profile(tx, who, kind, (phone, person), &key).await?
            {
                super::effects::record(tx, org, run, *employee, "profile_created", *employee)
                    .await?;
                recorded.profiles += 1;
            }
            if person["employment_type"].as_str().is_none()
                && let Some(phone) = phone
            {
                phone_fact(tx, who, phone).await?;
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
            let kind = change["to"]
                .as_str()
                .filter(|_| change["field"] == "employment_type");
            let created = match kind {
                Some(kind) => profile(tx, who, kind, (None, &Value::Null), &key).await?,
                None => false,
            };
            if created {
                super::effects::record(tx, org, run, *employee, "profile_created", *employee)
                    .await?;
                recorded.profiles += 1;
            }
            if !ledger(tx, org, actor, run, *employee, change).await? {
                continue;
            }
            recorded.ledgered += 1;
            // A profile recorded without a type is filled.
            if let Some(kind) = kind.filter(|_| !created) {
                let fill = |name: &str| (name == "employment_type").then(|| Some(kind.to_owned()));
                update_profile_in_tx(tx, who, true, fill).await?;
            }
        }
    }
    recorded.ledgered += first_sexes(tx, (org, actor, run), &sexes).await?;
    // After the first register records: a fact write creates the register row the sex insert keys on.
    for (employee, facts) in with_facts {
        recorded.ledgered += record_facts(tx, (org, actor, run), employee, &facts).await?;
    }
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

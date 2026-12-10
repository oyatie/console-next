//! MR-7: what an applied run records beyond the employee rows the leave
//! command wrote, from the plan the operator saw (the stored dry run, which
//! the apply re-planned and digest-checked):
//!
//! - every person the run inserted gets the employment profile when the file
//!   gave an employment type, and a current one is placed at their workplace
//!   (the first legal entity and workplace assignment, through the entity
//!   owner) unless unplaced;
//! - every change the run made to a person on file is a row of the BW-18
//!   correction ledger naming the run, and an employment type the person had
//!   none of creates their profile.
//!
//! Each write is skipped when already there, so a replayed settle (a second
//! apply, or one after a failure here) completes the run without doubling.

use console_entity_adapter_postgres::employment_hire::hire_all_in_tx;
use console_hr_domain::text::parse_yyyy_mm_dd;
use serde_json::{Value, json};
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::clock::today_kst;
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

/// r3:hire-16: a new person's sex as the first worker register record, with
/// its ledger row naming the run (once: a replayed settle writes nothing new).
async fn first_sex(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor, run, employee): (Uuid, Uuid, Uuid, Uuid),
    person: &Value,
) -> Result<bool, HrError> {
    let Some(sex) = person["sex"].as_str() else {
        return Ok(false);
    };
    let created: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO employee_register_facts (org_id, employee_id) VALUES ($1, $2) \
         ON CONFLICT (org_id, employee_id) DO NOTHING RETURNING employee_id",
    )
    .bind(org)
    .bind(employee)
    .fetch_optional(tx.as_mut())
    .await?;
    if created.is_none() {
        return Ok(false);
    }
    crate::register_facts::store::write_in_tx(
        tx,
        org,
        employee,
        &[("sex", Some(sex))],
        actor,
        None,
    )
    .await?;
    if created.is_some() {
        super::effects::record(tx, org, run, employee, "register_fact", employee).await?;
    }
    ledger(
        tx,
        org,
        actor,
        run,
        employee,
        &json!({ "field": "sex", "from": null, "to": sex }),
    )
    .await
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
/// people unplaced rather than a settle that can never finish.
async fn place(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor, run): (Uuid, Uuid, Uuid),
    people: &[(Uuid, &Value)],
) -> Result<usize, HrError> {
    let mut hires = Vec::with_capacity(people.len());
    for (employee, person) in people {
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
    let mut recorded = Recorded::default();
    let mut placing = Vec::new();
    for (source_key, employee, outcome, row) in &rows {
        let phone = phones.get(source_key).map(String::as_str);
        let who = (org, actor, *employee);
        let key = format!("import:{run}:{source_key}");
        if outcome == "INSERTED" {
            let person = &row["new_person"];
            if let Some(kind) = person["employment_type"].as_str()
                && profile(tx, who, kind, (phone, person), &key).await?
            {
                super::effects::record(tx, org, run, *employee, "profile_created", *employee)
                    .await?;
                recorded.profiles += 1;
            }
            if first_sex(tx, (org, actor, run, *employee), person).await? {
                recorded.ledgered += 1;
            }
            if person["workplace_id"].is_string() && person["status"] != "EXITED" {
                placing.push((*employee, person));
            }
            continue;
        }
        for change in row["diff"].as_array().into_iter().flatten() {
            if change["field"] == "employment_type"
                && let Some(kind) = change["to"].as_str()
                && profile(tx, who, kind, (None, &Value::Null), &key).await?
            {
                super::effects::record(tx, org, run, *employee, "profile_created", *employee)
                    .await?;
                recorded.profiles += 1;
            }
            if ledger(tx, org, actor, run, *employee, change).await? {
                recorded.ledgered += 1;
            }
        }
    }
    recorded.placed = place(tx, (org, actor, run), &placing).await?;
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

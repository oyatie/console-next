//! IMPORT-2 (decisions #25): what a tenant mapped once is offered again —
//! header labels → targets (`import_column_memory`, written when the
//! operator maps a sheet) and cell values → codes or records
//! (`import_value_memory`, written when a run is applied). The operator's
//! answer in a dry run always wins over memory; a remembered record that is
//! no longer usable (a dissolved unit, a closed workplace) is dropped, not used.

use std::collections::BTreeMap;

use console_hr_domain::import::detect::memory_key;
use console_hr_domain::import::exit_day::exit_day_memory_key;
use console_hr_domain::import::plan::Decisions;
use console_hr_domain::import::roster_cells::{SHEET_CONFIRMED, sheet_memory_key};
use console_kernel_core::OrgId;
use console_platform_db::with_org_conn;
use sqlx::Postgres;
use uuid::Uuid;

use crate::import::header::allowed_column_target;
use crate::{HrError, HrService};

impl HrService {
    /// The tenant's remembered header labels (memory key → target or none).
    pub async fn import_column_memory(
        &self,
        org: OrgId,
    ) -> Result<BTreeMap<String, Option<String>>, HrError> {
        with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let rows: Vec<(String, Option<String>)> = sqlx::query_as(
                    "SELECT header_key, target FROM import_column_memory WHERE org_id = $1",
                )
                .bind(*org.as_uuid())
                .fetch_all(tx.as_mut())
                .await?;
                Ok(rows
                    .into_iter()
                    .filter(|(key, target)| {
                        target
                            .as_deref()
                            .is_none_or(|target| allowed_column_target(key, target))
                    })
                    .collect())
            })
        })
        .await
    }
}

/// Upserts the labels the operator mapped.
pub async fn remember_columns(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    actor: Uuid,
    labels: &[(String, Option<String>)],
) -> Result<(), HrError> {
    for (key, target) in labels {
        if target
            .as_deref()
            .is_some_and(|target| !allowed_column_target(key, target))
        {
            continue;
        }
        sqlx::query(
            "INSERT INTO import_column_memory (org_id, header_key, target, updated_by) \
             VALUES ($1, $2, $3, $4) ON CONFLICT (org_id, header_key) \
             DO UPDATE SET target = EXCLUDED.target, updated_by = EXCLUDED.updated_by, updated_at = now()",
        )
        .bind(org)
        .bind(key)
        .bind(target)
        .bind(actor)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(())
}

/// The value maps of `decisions` as `(field, source value, mapped)`.
fn value_rows(decisions: &Decisions) -> Vec<(&'static str, &String, Option<String>)> {
    let id = |v: &Option<Uuid>| v.map(|id| id.to_string());
    let units = decisions
        .unit_map
        .iter()
        .map(|(k, v)| ("org_unit", k, id(v)));
    let places = decisions
        .workplace_map
        .iter()
        .map(|(k, v)| ("workplace", k, id(v)));
    let kinds = decisions
        .employment_type_map
        .iter()
        .map(|(k, v)| ("employment_type", k, v.clone()));
    let statuses = decisions
        .status_map
        .iter()
        .map(|(k, v)| ("employment_status", k, Some(v.clone())));
    let leaves = decisions
        .leave_type_map
        .iter()
        .map(|(k, v)| ("leave_type", k, Some(v.clone())));
    // Only a picked legal entity: an unanswered company is asked again, not remembered as "none".
    let companies = decisions
        .company_map
        .iter()
        .filter(|(_, v)| v.is_some())
        .map(|(k, v)| ("company", k, id(v)));
    units
        .chain(places)
        .chain(kinds)
        .chain(statuses)
        .chain(leaves)
        .chain(companies)
        .filter(|(_, k, _)| k.chars().count() <= 200)
        .collect()
}

/// Upserts every value map an applied run used.
pub async fn remember_values(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    actor: Uuid,
    decisions: &Decisions,
) -> Result<(), HrError> {
    for (field, value, mapped) in value_rows(decisions) {
        sqlx::query(
            "INSERT INTO import_value_memory (org_id, field, source_value, mapped, updated_by) \
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT (org_id, field, source_value) \
             DO UPDATE SET mapped = EXCLUDED.mapped, updated_by = EXCLUDED.updated_by, updated_at = now()",
        )
        .bind(org)
        .bind(field)
        .bind(value)
        .bind(mapped)
        .bind(actor)
        .execute(tx.as_mut())
        .await?;
    }
    Ok(())
}

/// Forgets what a rolled-back run mapped, so its file is read afresh: each remembered sheet,
/// label and value that still holds the run's answer. An entry written again after the run
/// mapped it (a later file answered the same) is that file's answer and stays.
pub async fn forget_run(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<(), HrError> {
    let (sheets, decisions): (Option<serde_json::Value>, Option<serde_json::Value>) =
        sqlx::query_as(
            "SELECT mapping_profile->'sheets', dry_run_decisions FROM data_import_runs \
              WHERE org_id = $1 AND id = $2",
        )
        .bind(org)
        .bind(run)
        .fetch_one(tx.as_mut())
        .await?;
    let mut labels: Vec<(String, Option<String>)> = Vec::new();
    for sheet in sheets
        .iter()
        .flat_map(|s| s.as_array().into_iter().flatten())
    {
        if let Some(name) = sheet["name"].as_str() {
            let answer = if sheet["status"] == "skipped" {
                "skip"
            } else {
                "import"
            };
            labels.push((sheet_memory_key(name), Some(answer.into())));
            // A sheet the run read may have been confirmed by its preview; that is forgotten too.
            if answer == "import" {
                labels.push((sheet_memory_key(name), Some(SHEET_CONFIRMED.into())));
            }
        }
        let used = (sheet["columns"].as_array().into_iter().flatten())
            .filter(|c| matches!(c["source"].as_str(), Some("operator" | "remembered")));
        for column in used {
            if let Some(label) = column["label"].as_str() {
                labels.push((memory_key(label), column["target"].as_str().map(Into::into)));
                // An exit heading a person left out is kept beside its answer too.
                labels.push((exit_day_memory_key(label), None));
            }
        }
        for exit in sheet["exit_columns"].as_array().into_iter().flatten() {
            if let (Some(label), Some(day)) = (exit["label"].as_str(), exit["day"].as_str()) {
                labels.push((exit_day_memory_key(label), Some(day.into())));
            }
        }
    }
    let (keys, targets): (Vec<_>, Vec<_>) = labels.into_iter().unzip();
    // A run's labels are written by its preview, in the transaction that stamps its creation.
    sqlx::query(
        "DELETE FROM import_column_memory m USING data_import_runs r, \
                unnest($3::text[], $4::text[]) AS k(header_key, target) \
          WHERE m.org_id = $1 AND r.org_id = $1 AND r.id = $2 AND m.header_key = k.header_key \
            AND m.target IS NOT DISTINCT FROM k.target AND m.updated_at <= r.created_at",
    )
    .bind(org)
    .bind(run)
    .bind(&keys)
    .bind(&targets)
    .execute(tx.as_mut())
    .await?;
    let Some(decisions) = decisions else {
        return Ok(());
    };
    let decisions: Decisions = serde_json::from_value(decisions)
        .map_err(|_| HrError::internal("stored import decisions are unreadable"))?;
    let rows = value_rows(&decisions);
    let fields: Vec<&str> = rows.iter().map(|r| r.0).collect();
    let values: Vec<&str> = rows.iter().map(|r| r.1.as_str()).collect();
    let mapped: Vec<Option<String>> = rows.into_iter().map(|r| r.2).collect();
    // Its values are written by each settle step, which also stamps the step's effects.
    sqlx::query(
        "DELETE FROM import_value_memory m \
          USING unnest($3::text[], $4::text[], $5::text[]) AS k(field, source_value, mapped) \
          WHERE m.org_id = $1 AND m.field = k.field AND m.source_value = k.source_value \
            AND m.mapped IS NOT DISTINCT FROM k.mapped \
            AND m.updated_at <= COALESCE( \
                (SELECT max(f.created_at) FROM import_run_effects f WHERE f.org_id = $1 AND f.run_id = $2), \
                (SELECT r.applied_at FROM data_import_runs r WHERE r.org_id = $1 AND r.id = $2))",
    )
    .bind(org)
    .bind(run)
    .bind(&fields)
    .bind(&values)
    .bind(&mapped)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// The remembered value maps as decisions (record ids parsed; a malformed
/// row is skipped).
pub async fn remembered_values(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<Decisions, HrError> {
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT field, source_value, mapped FROM import_value_memory WHERE org_id = $1",
    )
    .bind(org)
    .fetch_all(tx.as_mut())
    .await?;
    let mut out = Decisions::default();
    let id = |v: &Option<String>| v.as_deref().map(Uuid::parse_str).transpose().ok();
    for (field, value, mapped) in rows {
        match field.as_str() {
            "org_unit" => {
                if let Some(id) = id(&mapped) {
                    out.unit_map.insert(value, id);
                }
            }
            "workplace" => {
                if let Some(id) = id(&mapped) {
                    out.workplace_map.insert(value, id);
                }
            }
            "employment_type" => {
                out.employment_type_map.insert(value, mapped);
            }
            "employment_status" => {
                out.status_map.extend(mapped.map(|m| (value, m)));
            }
            "leave_type" => {
                out.leave_type_map.extend(mapped.map(|m| (value, m)));
            }
            "company" => {
                if let Some(Some(id)) = id(&mapped) {
                    out.company_map.insert(value, Some(id));
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

/// `operator` with the remembered entries it does not answer itself; the
/// second value lists which `(decision, key)` came from memory.
#[must_use]
pub fn merge(operator: &Decisions, memory: Decisions) -> (Decisions, Vec<(&'static str, String)>) {
    fn fill<V>(
        name: &'static str,
        into: &mut BTreeMap<String, V>,
        from: BTreeMap<String, V>,
        used: &mut Vec<(&'static str, String)>,
    ) {
        for (key, value) in from {
            if let std::collections::btree_map::Entry::Vacant(slot) = into.entry(key) {
                used.push((name, slot.key().clone()));
                slot.insert(value);
            }
        }
    }
    let mut out = operator.clone();
    let mut used = Vec::new();
    fill("unit_map", &mut out.unit_map, memory.unit_map, &mut used);
    fill(
        "workplace_map",
        &mut out.workplace_map,
        memory.workplace_map,
        &mut used,
    );
    fill(
        "employment_type_map",
        &mut out.employment_type_map,
        memory.employment_type_map,
        &mut used,
    );
    fill(
        "status_map",
        &mut out.status_map,
        memory.status_map,
        &mut used,
    );
    fill(
        "leave_type_map",
        &mut out.leave_type_map,
        memory.leave_type_map,
        &mut used,
    );
    fill(
        "company_map",
        &mut out.company_map,
        memory.company_map,
        &mut used,
    );
    (out, used)
}

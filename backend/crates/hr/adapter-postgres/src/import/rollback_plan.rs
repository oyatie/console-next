// SPDX-License-Identifier: LicenseRef-Proprietary
//! A bounded set of reads builds the inverse and its dependency proof.

use super::{Loaded, RollbackPreview, coded};
use crate::{HrError, import::caps::settings_in_tx};
use console_hr_domain::import::plan::{ENTITY_UNDECIDED, PLACE_FIELDS};
use console_hr_domain::import::rollback::{self, Blocker, BlockerKind, InverseField, InverseRow};
use console_kernel_core::tenant_phase::admit_write;
use console_kernel_core::{TenantPhase, WriteClass};
use console_ontology_canonical_adapter_postgres::employment::PlaceHead;
use console_platform_authz::Principal;
use console_settings_domain::SettingKey;
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

pub(super) async fn load(
    tx: &mut Transaction<'_, Postgres>,
    principal: &Principal,
    run: Uuid,
    deciding: Option<(Uuid, OffsetDateTime)>,
    lock: bool,
) -> Result<Loaded, HrError> {
    let org = *principal.org_id.as_uuid();
    let query = "SELECT r.status, r.rollback_ledger_complete, r.applied_at, r.dry_run_summary, r.apply_job->>'state' AS job_state, \
        ARRAY(SELECT employee_id FROM import_run_row_snapshots WHERE org_id=$1 AND run_id=$2 \
          UNION SELECT employee_id FROM import_run_effects WHERE org_id=$1 AND run_id=$2) AS expected_people, \
        EXISTS(SELECT 1 FROM change_requests c WHERE c.org_id=r.org_id AND c.subject_id=r.id \
            AND c.kind='IMPORT_ROLLBACK' AND c.status='OPEN' AND ($3::UUID IS NULL OR c.id<>$3))
        OR (COALESCE(r.rollback_job->>'state','')='queued' AND $3::UUID IS NULL) AS pending \
        FROM data_import_runs r WHERE r.org_id=$1 AND r.id=$2 AND r.entity_type='employee_hr'";
    let sql = if lock {
        format!("{query} FOR UPDATE OF r")
    } else {
        query.to_owned()
    };
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(org)
        .bind(run)
        .bind(deciding.map(|d| d.0))
        .fetch_optional(tx.as_mut())
        .await?
        .ok_or_else(|| coded("import_run_not_found"))?;
    let status: String = row.try_get("status")?;
    rollback::check_run(
        &status,
        row.try_get("rollback_ledger_complete")?,
        row.try_get("pending")?,
    )
    .map_err(coded)?;
    if row
        .try_get::<Option<String>, _>("job_state")?
        .is_some_and(|s| s != "done")
    {
        return Err(coded("import_run_not_applied"));
    }
    let phase: Option<String> =
        sqlx::query_scalar("SELECT phase FROM tenant_phase WHERE org_id=$1 FOR SHARE")
            .bind(org)
            .fetch_optional(tx.as_mut())
            .await?;
    let phase = TenantPhase::from_db(phase.as_deref());
    let setup = phase == TenantPhase::Setup;
    admit_write(
        phase,
        if setup {
            WriteClass::SetupVoid
        } else {
            WriteClass::Operational
        },
    )
    .map_err(crate::lifecycle::title_reason::coded)?;
    let keys = [
        SettingKey::ImportRollbackWindowDays,
        SettingKey::ApprovalPolicyImportRollback,
    ];
    let settings = settings_in_tx(tx, org, &keys).await?;
    let days = settings
        .get(&keys[0])
        .and_then(|v| v.as_int())
        .ok_or_else(|| HrError::internal("rollback window"))?;
    let routed = matches!(
        settings.get(&keys[1]),
        Some(console_settings_domain::SettingValue::Code("route"))
    );
    let applied: OffsetDateTime = row
        .try_get::<Option<OffsetDateTime>, _>("applied_at")?
        .ok_or_else(|| coded("import_run_not_applied"))?;
    let now: OffsetDateTime = sqlx::query_scalar("SELECT clock_timestamp()")
        .fetch_one(tx.as_mut())
        .await?;
    let basis = rollback::basis(setup, applied, deciding.map_or(now, |d| d.1), days, routed)
        .map_err(coded)?;
    let plan: Value = row.try_get("dry_run_summary")?;
    // The same ordered locks as correction/void serialize the re-check with later personnel writes.
    let head_sql = "/* import_rollback:heads */ SELECT e.id, e.employee_number, to_jsonb(e) AS head, \
        n.name,e.hire_date,e.exit_date,e.job,e.position,e.worksite_name,e.worksite_address, \
        to_char(n.birth_date,'YYYY-MM-DD') AS birth_date,e.work_email,e.id_type, \
        e.grade_id::text,e.job_title_id::text,e.position_kind_id::text,e.job_id::text,e.job_family_id::text, \
        e.employment_status,e.updated_at,e.identity_review_required, \
        p.employee_id IS NOT NULL AS has_profile, \
        CASE WHEN console_employee_facts(e.org_id,e.id) ? 'phone' THEN console_employee_facts(e.org_id,e.id)->>'phone' \
          ELSE p.phone_e164 END AS phone_e164,p.employment_type,p.base_pay::text AS base_pay,p.pay_unit, \
        to_char(p.probation_end_date,'YYYY-MM-DD') AS probation_end_date,p.probation_confirmed_at IS NOT NULL AS probation_confirmed, \
        to_char(p.contract_end_date,'YYYY-MM-DD') AS contract_end_date, \
        to_jsonb(p) AS profile, s.outcome, s.before, s.source_key, \
        (SELECT b.name FROM import_run_effects f JOIN branches b ON b.org_id=f.org_id AND b.id=e.home_branch_id \
          WHERE f.org_id=e.org_id AND f.run_id=$2 AND f.employee_id=e.id AND f.effect='home_branch_set') AS imported_branch, \
        COALESCE((SELECT jsonb_agg(f.effect ORDER BY f.effect) FROM import_run_effects f \
            WHERE f.org_id=e.org_id AND f.run_id=$2 AND f.employee_id=e.id AND f.effect<>'head_settled'),'[]') AS effects \
        FROM employees e JOIN person_employees_current n ON n.org_id=e.org_id AND n.id=e.id \
        LEFT JOIN employee_employment_profiles p ON p.org_id=e.org_id AND p.employee_id=e.id \
        LEFT JOIN import_run_row_snapshots s ON s.org_id=e.org_id AND s.run_id=$2 AND s.employee_id=e.id \
        WHERE e.org_id=$1 AND (s.employee_id IS NOT NULL OR EXISTS(SELECT 1 FROM import_run_effects f \
            WHERE f.org_id=e.org_id AND f.run_id=$2 AND f.employee_id=e.id)) ORDER BY e.id";
    let head_sql = if lock {
        format!("{head_sql} FOR UPDATE OF e")
    } else {
        head_sql.to_owned()
    };
    let heads = sqlx::query(sqlx::AssertSqlSafe(head_sql))
        .bind(org)
        .bind(run)
        .fetch_all(tx.as_mut())
        .await?;
    let planned: std::collections::BTreeMap<_, _> = plan["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["source_key"].as_str().map(|key| (key, r)))
        .collect();
    // People the run placed whose assignment changed since.
    let moved: Vec<Uuid> = sqlx::query_scalar(
        "SELECT f.employee_id FROM import_run_effects f \
         WHERE f.org_id=$1 AND f.run_id=$2 AND f.effect='placed' AND EXISTS ( \
           SELECT 1 FROM employment_assignments a WHERE a.org_id=f.org_id AND a.employee_id=f.employee_id \
             AND CASE WHEN a.id=f.target_id THEN a.superseded_at IS NOT NULL OR a.valid_to IS NOT NULL \
                 ELSE a.superseded_at IS NULL END)",
    )
    .bind(org)
    .bind(run)
    .fetch_all(tx.as_mut())
    .await?;
    let mut unplaced = Vec::new();
    let mut locked_heads = std::collections::BTreeMap::new();
    let mut inverse = Vec::with_capacity(heads.len());
    let mut blockers = Vec::new();
    for head in &heads {
        let id: Uuid = head.try_get("id")?;
        let number: Option<String> = head.try_get("employee_number")?;
        let inserted = head.try_get::<Option<String>, _>("outcome")?.as_deref() == Some("INSERTED");
        let source: Option<String> = head.try_get("source_key")?;
        let before: Option<Value> = head.try_get("before")?;
        let live: Value = head.try_get("head")?;
        let profile: Option<Value> = head.try_get("profile")?;
        let mut fields = Vec::new();
        if !inserted {
            let planned = source.as_deref().and_then(|key| planned.get(key).copied());
            for change in planned
                .into_iter()
                .flat_map(|r| r["diff"].as_array().into_iter().flatten())
            {
                let Some(field) = change["field"].as_str() else {
                    continue;
                };
                // Shown as the plan had it; undone with the assignment.
                if PLACE_FIELDS.contains(&field) {
                    fields.push(InverseField {
                        field: field.into(),
                        current: change["to"].as_str().map(str::to_owned),
                        before: change["from"].as_str().map(str::to_owned),
                    });
                    continue;
                }
                let current = if field == "employment_type" {
                    profile.as_ref().and_then(|p| p[field].as_str())
                } else {
                    live[field].as_str()
                };
                let expected = change["to"].as_str();
                // In setup a later edit goes back with the run (owner: history never blocks a
                // setup undo); after go-live it holds the rollback.
                if !setup && current != expected {
                    blockers.push(Blocker {
                        employee_id: id,
                        employee_number: number.clone(),
                        kind: BlockerKind::ChangedSince,
                        field: Some(field.into()),
                        record: format!("/people/{id}"),
                        since: live["updated_at"].as_str().unwrap_or_default().into(),
                    });
                }
                // A profile did not exist before its creation; scalar before-images stay in the snapshot.
                let old = before.as_ref().and_then(|v| v[field].as_str());
                fields.push(InverseField {
                    field: field.into(),
                    current: current.map(str::to_owned),
                    before: old.map(str::to_owned),
                });
            }
            let place = planned.map(|r| &r["first_place"]);
            if let Some(place) = place.filter(|place| place.is_object()) {
                let joined = !place["org_unit_id"].is_null();
                let left = joined && live["org_unit_id"] != place["org_unit_id"];
                if !setup && (left || moved.contains(&id)) {
                    blockers.push(Blocker {
                        employee_id: id,
                        employee_number: number.clone(),
                        kind: BlockerKind::ChangedSince,
                        field: Some("workplace".into()),
                        record: format!("/people/{id}"),
                        since: live["updated_at"].as_str().unwrap_or_default().into(),
                    });
                }
                let before = |name: &str| fields.iter().find(|f| f.field == name);
                unplaced.push(PlaceHead {
                    employee_id: id,
                    company: (place["first_entity"] == true).then(|| ENTITY_UNDECIDED.to_owned()),
                    department: joined
                        .then(|| (None, before("org_unit").and_then(|f| f.before.clone()))),
                    unresolved: (!place["unresolved_org_unit"].is_null()).then(String::new),
                });
            }
        }
        // Facts the run recorded go back to what the plan saw before them.
        let recorded_facts: Vec<&Value> = if inserted {
            Vec::new()
        } else {
            let key = source.as_deref();
            (key.and_then(|key| planned.get(key).copied()).into_iter())
                .flat_map(|r| {
                    let facts = r["facts"].as_array().into_iter().flatten();
                    facts.chain(r["staged_facts"].as_array().into_iter().flatten())
                })
                .collect()
        };
        let rows = if recorded_facts.is_empty() {
            Default::default()
        } else {
            (
                crate::register_facts::store::load_in_tx(tx, org, id).await?,
                crate::personal_facts::store::load_in_tx(tx, org, id).await?,
            )
        };
        // A registration number is no ledger fact: it goes back with its own recorded effect.
        let names: Vec<&str> = (fields.iter().map(|f| f.field.as_str()))
            .chain((recorded_facts.iter()).filter_map(|f| f["field"].as_str().or(f.as_str())))
            .filter(|field| *field != "rrn" && !PLACE_FIELDS.contains(field))
            .collect();
        let now = crate::corrections::LockedEmployee::for_import_rollback(head, &names, rows)?;
        if !recorded_facts.is_empty() {
            let who = (org, run, id, number.as_deref());
            let since = live["updated_at"].as_str().unwrap_or_default();
            let (inverse_facts, held) = crate::import::rollback_facts::inverse(
                tx,
                who,
                &now,
                &recorded_facts,
                (setup, since),
            )
            .await?;
            fields.extend(inverse_facts);
            blockers.extend(held);
        }
        if lock && !inserted && !fields.is_empty() {
            locked_heads.insert(id, now);
        }
        if let Some(branch) = head.try_get::<Option<String>, _>("imported_branch")? {
            fields.push(InverseField {
                field: "home_branch_id".into(),
                current: Some(branch),
                before: None,
            });
        }
        let effects: Value = head.try_get("effects")?;
        inverse.push(InverseRow {
            employee_id: id,
            employee_number: number,
            inserted,
            fields,
            effects: effects
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect(),
        });
    }
    let later =
        crate::import::rollback_dependencies::blockers(tx, (org, run, applied), setup).await?;
    blockers.extend(later);
    let visible: std::collections::BTreeSet<_> = inverse.iter().map(|r| r.employee_id).collect();
    // A person the run expected and nobody sees now: after go-live a change to hold on; in setup
    // a registration already cancelled, with nothing left to reverse.
    for id in row.try_get::<Vec<Uuid>, _>("expected_people")? {
        if !setup && !visible.contains(&id) {
            blockers.push(Blocker {
                employee_id: id,
                employee_number: None,
                kind: BlockerKind::ChangedSince,
                field: None,
                record: format!("/people/{id}"),
                since: applied
                    .format(&Rfc3339)
                    .map_err(|_| HrError::internal("rollback time"))?,
            });
        }
    }
    rollback::remove_redundant_changed_since(&mut blockers);
    let digest = rollback::preview_digest(&inverse, &blockers)
        .map_err(|_| HrError::internal("rollback digest"))?;
    Ok(Loaded {
        heads: locked_heads,
        unplaced,
        routed,
        preview: RollbackPreview {
            run_id: run,
            mode: if setup { "SETUP" } else { "GOVERNED" },
            basis,
            window_until: (!setup).then_some(applied + Duration::days(days)),
            window_days: days,
            rows: inverse,
            allowed: if blockers.is_empty() {
                vec!["rollback"]
            } else {
                vec![]
            },
            blockers,
            preview_digest: digest,
            removes: None,
        },
    })
}

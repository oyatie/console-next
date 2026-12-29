// SPDX-License-Identifier: LicenseRef-Proprietary
//! A bounded set of reads builds the inverse and its dependency proof.

use super::{Loaded, RollbackPreview, coded};
use crate::import::own_lines::leave_own;
use crate::{HrError, import::caps::settings_in_tx};
use console_hr_domain::import::plan::{ENTITY_UNDECIDED, PLACE_FIELDS};
use console_hr_domain::import::rollback::{self, Blocker, BlockerKind, InverseField, InverseRow};
use console_kernel_core::tenant_phase::admit_write;
use console_kernel_core::{TenantPhase, UserId, WriteClass};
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
    (deciding, asked_by): (Option<(Uuid, OffsetDateTime)>, Option<Uuid>),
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
    let heads = locked_or_read(tx, org, run, lock).await?;
    let planned: std::collections::BTreeMap<_, _> = plan["rows"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["source_key"].as_str().map(|key| (key, r)))
        .collect();
    let moved = moved_since(tx, org, run).await?;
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
                        employee_name: None,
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
                // The department the run gave, else the one it found: another came by hand.
                let unit = ["org_unit_id_before", "org_unit_id"][usize::from(joined)];
                if !setup && (live["org_unit_id"] != place[unit] || moved.contains(&id)) {
                    blockers.push(Blocker {
                        employee_id: id,
                        employee_number: number.clone(),
                        employee_name: None,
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
                    // The earlier file's text again; without one the queue forgets this run's.
                    unresolved: (!place["unresolved_org_unit"].is_null()).then(|| {
                        place["unresolved_before"]
                            .as_str()
                            .unwrap_or_default()
                            .into()
                    }),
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
        let mut now = crate::corrections::LockedEmployee::for_import_rollback(head, &names, rows)?;
        if !recorded_facts.is_empty() {
            let who = (org, run, id, number.as_deref());
            let since = live["updated_at"].as_str().unwrap_or_default();
            let (inverse_facts, held) = crate::import::rollback_facts::inverse(
                tx,
                who,
                &mut now,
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
                employee_name: None,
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
    name_blockers(&heads, &mut blockers)?;
    // The digest is of what the one who asked saw: whoever decides then leaves their own line as well.
    let me = principal.user_id;
    let asker = asked_by.map_or(me, UserId::from_uuid);
    let mut plan = (inverse, blockers);
    let mut own = leave_own(tx, principal.org_id, asker, &mut plan).await?;
    let digest = rollback::preview_digest(&plan.0, &plan.1)
        .map_err(|_| HrError::internal("rollback digest"))?;
    if asker != me {
        let (rows, flagged) = leave_own(tx, principal.org_id, me, &mut plan).await?;
        own.0.extend(rows);
        own.1.extend(flagged);
    }
    let ((inverse, blockers), (own_rows, flagged)) = (plan, own);
    // Whoever keeps their line keeps the first place it gave them.
    unplaced.retain(|h: &PlaceHead| !own_rows.iter().any(|r| r.employee_id == h.employee_id));
    Ok(Loaded {
        heads: locked_heads,
        unplaced,
        routed,
        flagged,
        preview: RollbackPreview {
            run_id: run,
            mode: if setup { "SETUP" } else { "GOVERNED" },
            basis,
            window_until: (!setup).then_some(applied + Duration::days(days)),
            window_days: days,
            allowed: if blockers.is_empty() && !(inverse.is_empty() && !own_rows.is_empty()) {
                vec!["rollback"]
            } else {
                vec![]
            },
            rows: inverse,
            own_rows,
            blockers,
            preview_digest: digest,
            removes: None,
            stays: Vec::new(),
        },
    })
}

#[path = "rollback_heads.rs"]
mod heads;
use heads::{locked_or_read, moved_since, name_blockers};

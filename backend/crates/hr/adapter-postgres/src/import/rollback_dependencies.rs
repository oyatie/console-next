// SPDX-License-Identifier: LicenseRef-Proprietary
//! What later work stands on a run's people: work records, later runs, linked accounts and changes made
//! since, read as one set (no check query per person).

use crate::HrError;
use console_hr_domain::import::rollback::{self, Blocker};
use sqlx::{Postgres, Row, Transaction};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

/// The blockers later work raises against rolling back `run` (applied at `applied`). In setup a
/// later edit and a work record go back with the run (owner: history never blocks a setup undo);
/// a merged identity, a later run and a linked account still hold it.
/// A profile the run created is compared as it was then: the history the database keeps of its type
/// is cut back to the first entry, as an undone later run leaves its own there. An order that changed
/// a type the run wrote is counted itself: a change away and back leaves the same type.
pub(super) async fn blockers(
    tx: &mut Transaction<'_, Postgres>,
    (org, run, applied): (Uuid, Uuid, OffsetDateTime),
    setup: bool,
) -> Result<Vec<Blocker>, HrError> {
    let mut blockers = Vec::new();
    let dependencies=sqlx::query("/* import_rollback:blockers */ WITH people AS ( \
        SELECT e.id, e.employee_number, e.updated_at, s.outcome='INSERTED' AS inserted, \
          (SELECT max(f.created_at) FROM import_run_effects f WHERE f.org_id=e.org_id AND f.run_id=$2 AND f.employee_id=e.id) AS settled \
        FROM employees e LEFT JOIN import_run_row_snapshots s ON s.org_id=e.org_id AND s.run_id=$2 AND s.employee_id=e.id \
        WHERE e.org_id=$1 AND (s.employee_id IS NOT NULL OR EXISTS(SELECT 1 FROM import_run_effects f WHERE f.org_id=$1 AND f.run_id=$2 AND f.employee_id=e.id)) \
        ) SELECT p.id, p.employee_number, p.updated_at, p.settled, p.inserted, \
        EXISTS(SELECT 1 FROM employee_exit_cases c WHERE c.org_id=$1 AND c.employee_id=p.id) OR \
        EXISTS(SELECT 1 FROM employee_lifecycle_events l WHERE l.org_id=$1 AND l.employee_id=p.id AND l.state='APPLIED' \
          AND NOT EXISTS(SELECT 1 FROM import_run_effects f WHERE f.org_id=$1 AND f.run_id=$2 AND f.target_id=l.id AND f.effect IN ('setup_leave','onboard_scheduled'))) OR \
        EXISTS(SELECT 1 FROM employee_attendance_records a WHERE a.org_id=$1 AND a.employee_id=p.id) OR \
        EXISTS(SELECT 1 FROM payroll_draft_lines a WHERE a.org_id=$1 AND a.employee_id=p.id) AS work_record, \
        EXISTS(SELECT 1 FROM users u WHERE u.org_id=$1 AND u.employee_id=p.id) AS account_linked, \
        EXISTS(SELECT 1 FROM import_run_row_snapshots s JOIN data_import_runs r ON r.org_id=s.org_id AND r.id=s.run_id \
          WHERE s.org_id=$1 AND s.employee_id=p.id AND s.run_id<>$2 AND r.status='APPLIED' AND r.applied_at>$3) OR \
        EXISTS(SELECT 1 FROM import_run_effects f JOIN data_import_runs r ON r.org_id=f.org_id AND r.id=f.run_id \
          WHERE f.org_id=$1 AND f.employee_id=p.id AND f.run_id<>$2 AND r.status='APPLIED' AND r.applied_at>$3) AS later_run, \
        EXISTS(SELECT 1 FROM employee_corrections c WHERE c.org_id=$1 AND c.employee_id=p.id \
          AND c.import_run_id IS DISTINCT FROM $2 AND c.created_at>p.settled \
          AND NOT EXISTS(SELECT 1 FROM data_import_runs cr WHERE cr.org_id=c.org_id AND cr.id=c.import_run_id AND cr.status='ROLLED_BACK') AND (p.inserted OR EXISTS ( \
            SELECT 1 FROM data_import_runs ir CROSS JOIN LATERAL jsonb_array_elements(ir.dry_run_summary->'rows') pr(row) \
            CROSS JOIN LATERAL jsonb_array_elements(COALESCE(pr.row->'diff','[]')) df(change) \
            WHERE ir.org_id=$1 AND ir.id=$2 AND pr.row->>'employee_id'=p.id::TEXT AND df.change->>'field'=c.field))) OR \
        EXISTS(SELECT 1 FROM import_run_effects f JOIN employees e ON e.org_id=f.org_id AND e.id=f.employee_id \
          WHERE f.org_id=$1 AND f.run_id=$2 AND f.employee_id=p.id AND f.effect='home_branch_set' AND e.home_branch_id IS DISTINCT FROM f.target_id) OR \
        EXISTS(SELECT 1 FROM import_run_effects f JOIN employee_employment_profiles ep ON ep.org_id=f.org_id AND ep.employee_id=f.target_id \
          WHERE f.org_id=$1 AND f.run_id=$2 AND f.employee_id=p.id AND f.effect='profile_created' AND f.target_digest IS DISTINCT FROM encode(sha256(convert_to(jsonb_set(to_jsonb(ep),'{asof_history}',jsonb_build_array(ep.asof_history->0))::text,'UTF8')),'hex')) OR \
        EXISTS(SELECT 1 FROM import_run_effects f JOIN employee_register_facts rf ON rf.org_id=f.org_id AND rf.employee_id=f.target_id \
          WHERE f.org_id=$1 AND f.run_id=$2 AND f.employee_id=p.id AND f.effect='register_fact' AND rf.updated_at>p.settled) OR \
        EXISTS(SELECT 1 FROM employee_lifecycle_events l WHERE l.org_id=$1 AND l.employee_id=p.id AND l.state='APPLIED' \
          AND l.event_type IN ('EMPLOYMENT_TYPE_CHANGE','CONTRACT_RENEWAL','REHIRE') AND COALESCE(l.applied_at,l.created_at)>p.settled \
          AND NOT EXISTS(SELECT 1 FROM employee_lifecycle_events v WHERE v.org_id=l.org_id AND v.voids_event_id=l.id) \
          AND (EXISTS(SELECT 1 FROM import_run_effects f WHERE f.org_id=$1 AND f.run_id=$2 AND f.employee_id=p.id AND f.effect='profile_created') \
            OR EXISTS(SELECT 1 FROM employee_corrections c WHERE c.org_id=$1 AND c.import_run_id=$2 AND c.employee_id=p.id AND c.field='employment_type'))) AS changed_since, \
        EXISTS(SELECT 1 FROM employee_identity_resolutions m WHERE m.org_id=$1 \
          AND (m.employee_id=p.id OR m.merged_into_employee_id=p.id) AND m.merged_into_employee_id IS NOT NULL) AS merged, \
        EXISTS(SELECT 1 FROM employee_corrections c JOIN data_import_runs cr ON cr.org_id=c.org_id AND cr.id=c.import_run_id \
          WHERE c.org_id=$1 AND c.employee_id=p.id AND c.reason_code='IMPORT_ROLLBACK' AND cr.status='ROLLED_BACK' \
            AND c.created_at=p.updated_at) AS rollback_version \
        FROM people p")
        .bind(org).bind(run).bind(applied).fetch_all(tx.as_mut()).await?;
    for d in dependencies {
        let id: Uuid = d.try_get("id")?;
        let inserted = d.try_get::<Option<bool>, _>("inserted")?.unwrap_or(false);
        let updated: OffsetDateTime = d.try_get("updated_at")?;
        let settled: Option<OffsetDateTime> = d.try_get("settled")?;
        let facts = rollback::Dependencies {
            work_record_runs: if !setup && d.try_get("work_record")? {
                vec![None]
            } else {
                vec![]
            },
            changed_since: d.try_get::<bool, _>("merged")?
                || (!setup
                    && (d.try_get::<bool, _>("changed_since")?
                        || (inserted
                            && settled.is_none_or(|s| updated > s)
                            && !d.try_get::<bool, _>("rollback_version")?))),
            later_run: d.try_get("later_run")?,
            account_linked: d.try_get("account_linked")?,
        };
        for kind in facts.kinds(run, inserted) {
            blockers.push(Blocker {
                employee_id: id,
                employee_number: d.try_get("employee_number")?,
                kind,
                field: None,
                record: format!("/people/{id}"),
                since: updated
                    .format(&Rfc3339)
                    .map_err(|_| HrError::internal("rollback dependency time"))?,
            });
        }
    }
    Ok(blockers)
}

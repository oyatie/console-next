// SPDX-License-Identifier: LicenseRef-Proprietary
//! The people a rollback reads: everyone the run wrote on, and whose place moved after it.

use std::collections::{BTreeSet, HashMap};

use console_hr_domain::import::rollback::{Blocker, BlockerKind};
use sqlx::{Postgres, Row, Transaction, postgres::PgRow};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};
use uuid::Uuid;

use crate::HrError;

/// Everyone the run wrote on, as they are now; locked for the rollback itself.
pub(super) async fn locked_or_read(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
    lock: bool,
) -> Result<Vec<PgRow>, HrError> {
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
    Ok(sqlx::query(sqlx::AssertSqlSafe(head_sql))
        .bind(org)
        .bind(run)
        .fetch_all(tx.as_mut())
        .await?)
}

/// Says who each blocker is about. Somebody no read finds any more keeps only their id.
pub(super) fn name_blockers(heads: &[PgRow], blockers: &mut [Blocker]) -> Result<(), HrError> {
    if blockers.is_empty() {
        return Ok(());
    }
    let mut names: HashMap<Uuid, Option<String>> = HashMap::with_capacity(heads.len());
    for head in heads {
        names.insert(head.try_get("id")?, head.try_get("name")?);
    }
    for blocker in blockers {
        blocker.employee_name = names.get(&blocker.employee_id).cloned().flatten();
    }
    Ok(())
}

/// People the run placed whose assignment changed since.
pub(super) async fn moved_since(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<Vec<Uuid>, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT f.employee_id FROM import_run_effects f \
         WHERE f.org_id=$1 AND f.run_id=$2 AND f.effect='placed' AND EXISTS ( \
           SELECT 1 FROM employment_assignments a WHERE a.org_id=f.org_id AND a.employee_id=f.employee_id \
             AND CASE WHEN a.id=f.target_id THEN a.superseded_at IS NOT NULL OR a.valid_to IS NOT NULL \
                 ELSE a.superseded_at IS NULL END)",
    )
    .bind(org)
    .bind(run)
    .fetch_all(tx.as_mut())
    .await?)
}

/// The people the run expected and nobody sees now: after go-live a change to hold on; in setup a
/// registration already cancelled, with nothing left to reverse.
pub(super) fn gone(
    expected: Vec<Uuid>,
    visible: &BTreeSet<Uuid>,
    applied: OffsetDateTime,
) -> Result<Vec<Blocker>, HrError> {
    let since = applied
        .format(&Rfc3339)
        .map_err(|_| HrError::internal("rollback time"))?;
    let hold = |id| Blocker {
        employee_id: id,
        employee_number: None,
        employee_name: None,
        kind: BlockerKind::ChangedSince,
        field: None,
        record: format!("/people/{id}"),
        since: since.clone(),
    };
    let left = expected.into_iter().filter(|id| !visible.contains(id));
    Ok(left.map(hold).collect())
}

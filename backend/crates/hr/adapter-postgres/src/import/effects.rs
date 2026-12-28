// SPDX-License-Identifier: LicenseRef-Proprietary
//! Append-only provenance for the effects settled by an employee import.

use console_kernel_core::{OrgId, UserId};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::apply_drive_helpers::flag_own_lines;
use super::own_lines::{makers, own_lines};
use crate::HrError;

/// Record an actual write in the same transaction as the import effect.
///
/// # Errors
/// A database error, including an invalid effect or mismatched tenant.
pub async fn record(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
    employee: Uuid,
    effect: &str,
    target: Uuid,
) -> Result<(), HrError> {
    record_all(tx, org, run, effect, &[(employee, target)]).await
}

/// [`record`] for many `(employee, target)` writes of one effect, in one statement.
///
/// # Errors
/// A database error, including an invalid effect or mismatched tenant.
pub async fn record_all(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
    effect: &str,
    writes: &[(Uuid, Uuid)],
) -> Result<(), HrError> {
    if writes.is_empty() {
        return Ok(());
    }
    let (employees, targets): (Vec<Uuid>, Vec<Uuid>) = writes.iter().copied().unzip();
    sqlx::query(
        "INSERT INTO import_run_effects (org_id, run_id, employee_id, effect, target_id, target_digest) \
         SELECT $1, $2, w.employee, $3, w.target, CASE WHEN $3 = 'profile_created' THEN \
           (SELECT encode(sha256(convert_to(to_jsonb(p)::text,'UTF8')),'hex') FROM employee_employment_profiles p \
            WHERE p.org_id=$1 AND p.employee_id=w.target) END \
         FROM unnest($4::uuid[], $5::uuid[]) w(employee, target) \
         ON CONFLICT (org_id, run_id, employee_id, effect, target_id) DO NOTHING",
    )
    .bind(org)
    .bind(run)
    .bind(effect)
    .bind(employees)
    .bind(targets)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// Mark each head only after all writes for these source rows have settled.
///
/// # Errors
/// A database error while storing the completion baseline.
pub async fn capture_heads(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
    keys: &[String],
) -> Result<(), HrError> {
    sqlx::query(
        "INSERT INTO import_run_effects \
         (org_id, run_id, employee_id, effect, target_id, created_at) \
         SELECT s.org_id, s.run_id, s.employee_id, 'head_settled', e.id, clock_timestamp() \
         FROM import_run_row_snapshots s \
         JOIN employees e ON e.org_id = s.org_id AND e.id = s.employee_id \
         WHERE s.org_id = $1 AND s.run_id = $2 AND s.source_key = ANY($3::TEXT[]) \
         ON CONFLICT (org_id, run_id, employee_id, effect, target_id) DO NOTHING",
    )
    .bind(org)
    .bind(run)
    .bind(keys)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// Establish missing routing branches for this chunk through the import-scoped command.
/// The command records provenance only when it actually assigns a branch.
pub async fn assign_home_branches(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    actor: Uuid,
    run: Uuid,
    keys: &[String],
) -> Result<(), HrError> {
    let people: Vec<Uuid> = sqlx::query_scalar(
        "WITH people AS (SELECT s.employee_id FROM import_run_row_snapshots s WHERE s.org_id=$1 AND s.run_id=$2 AND s.source_key=ANY($3) \
         UNION SELECT (p.row->>'employee_id')::UUID FROM data_import_runs r \
         CROSS JOIN LATERAL jsonb_array_elements(r.dry_run_summary->'rows') p(row) \
         WHERE r.org_id=$1 AND r.id=$2 AND p.row->>'source_key'=ANY($3) AND p.row->>'employee_id' IS NOT NULL) \
         SELECT e.id FROM people p JOIN employees e ON e.org_id=$1 AND e.id=p.employee_id \
         WHERE e.home_branch_id IS NULL AND e.employment_status IN ('ACTIVE','ON_LEAVE') \
         AND EXISTS (SELECT 1 FROM employment_assignments a JOIN workplaces w ON w.org_id=a.org_id AND w.id=a.workplace_id \
           WHERE a.org_id=$1 AND a.employee_id=e.id AND a.superseded_at IS NULL AND w.default_branch_id IS NOT NULL \
             AND a.valid_from <= (now() AT TIME ZONE 'Asia/Seoul')::DATE \
             AND (a.valid_to IS NULL OR a.valid_to > (now() AT TIME ZONE 'Asia/Seoul')::DATE)) ORDER BY e.id",
    ).bind(org).bind(run).bind(keys).fetch_all(tx.as_mut()).await?;
    if people.is_empty() {
        return Ok(());
    }
    let (tenant, writer) = (OrgId::from_uuid(org), UserId::from_uuid(actor));
    let who = makers(tx, tenant, run, writer).await?;
    let own = own_lines(tx, tenant, who, &people).await?;
    flag_own_lines(tx, tenant, run, own.passed).await?;
    let trace = console_kernel_core::TraceContext::generate();
    for employee in people.into_iter().filter(|id| !own.left.contains(id)) {
        sqlx::query("SELECT import_api.set_employee_import_home_branch($1,$2,$3,$4,$5,$6)")
            .bind(org)
            .bind(run)
            .bind(employee)
            .bind(actor)
            .bind(trace.trace_id())
            .bind(trace.span_id())
            .execute(tx.as_mut())
            .await
            .map_err(|error| super::apply::apply_failure(error.into()))?;
    }
    Ok(())
}

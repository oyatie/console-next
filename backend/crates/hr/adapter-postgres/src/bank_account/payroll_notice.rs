// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who is told of a salary account change beyond the employee. A write while its owner is on a
//! payroll run not yet paid tells the approvers named on that run's current round and every holder
//! of Bank edit over the person, so nobody pays the run to an account they did not know had changed.
//! An employee's report of a change they did not make tells every Bank edit holder over them, and
//! the approvers of their open runs. The actor is never told.
use console_kernel_core::OrgId;
use console_platform_authz::access::Level;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use super::access::bank_level_for;
use super::store::Writer;
use crate::HrError;

/// The runs `w.employee` is on that are not yet paid, issued or void.
async fn open_runs(tx: &mut Transaction<'_, Postgres>, w: &Writer) -> Result<Vec<Uuid>, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT DISTINCT r.id FROM payroll_draft_lines l \
           JOIN payroll_draft_runs r ON r.org_id = l.org_id AND r.id = l.run_id \
          WHERE l.org_id = $1 AND l.employee_id = $2 AND l.calculation_status <> 'VOID' \
            AND r.status NOT IN ('PAID', 'ISSUED', 'VOID')",
    )
    .bind(w.org)
    .bind(w.employee)
    .fetch_all(tx.as_mut())
    .await?)
}

/// Every active account but the actor's holding Bank edit over `w.employee`.
async fn bank_editors(
    tx: &mut Transaction<'_, Postgres>,
    w: &Writer,
) -> Result<Vec<Uuid>, HrError> {
    // Accounts that may hold Bank edit; the grant decision over the person settles each.
    let candidates: Vec<Uuid> = sqlx::query_scalar(
        "SELECT u.id FROM users u WHERE u.org_id = $1 AND u.is_active AND u.id <> $2 \
            AND (u.is_tenant_ops OR EXISTS ( \
                 SELECT 1 FROM access_grants g \
                   JOIN access_roles r ON r.org_id = g.org_id AND r.id = g.role_id AND r.status = 'ACTIVE' \
                   JOIN access_role_lines l ON l.org_id = r.org_id AND l.role_id = r.id AND l.version = r.version \
                  WHERE g.org_id = u.org_id AND g.account_id = u.id AND g.status = 'ACTIVE' \
                    AND l.domain = 'bank'))",
    )
    .bind(w.org)
    .bind(w.actor)
    .fetch_all(tx.as_mut())
    .await?;
    let mut holders = Vec::new();
    for user in candidates {
        if bank_level_for(tx, OrgId::from_uuid(w.org), user, w.employee, Level::Edit).await? {
            holders.push(user);
        }
    }
    Ok(holders)
}

/// One `body` notice per run in `runs`, linked to it, to the approvers of its current round and to
/// `holders`; never to the actor.
async fn notify_runs(
    tx: &mut Transaction<'_, Postgres>,
    w: &Writer,
    runs: &[Uuid],
    holders: &[Uuid],
    body: &str,
) -> Result<(), HrError> {
    sqlx::query(
        "INSERT INTO notifications (org_id, recipient_user_id, category, body, link, dedup_key) \
         SELECT $1, x.recipient, 'payroll.bank_account', $6, \
                jsonb_build_object('type', 'object', 'kind', 'payroll_run', 'id', x.run::text), \
                $6 || ':' || $2::text || ':' || x.run::text || ':' \
                  || to_char(now(), 'YYYYMMDDHH24MISSUS') \
           FROM (SELECT s.run_id AS run, a.recipient \
                   FROM payroll_run_approval_steps s \
                  CROSS JOIN LATERAL unnest(COALESCE(s.eligible_user_ids, '{}') || s.assigned_user_id) a(recipient) \
                  WHERE s.org_id = $1 AND s.run_id = ANY($3) \
                    AND s.round = (SELECT max(m.round) FROM payroll_run_approval_steps m \
                                    WHERE m.org_id = s.org_id AND m.run_id = s.run_id) \
                 UNION \
                 SELECT run, recipient FROM unnest($3::uuid[]) run CROSS JOIN unnest($4::uuid[]) recipient) x \
          WHERE x.recipient IS NOT NULL AND x.recipient <> $5 \
         ON CONFLICT (org_id, recipient_user_id, dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING",
    )
    .bind(w.org)
    .bind(w.employee)
    .bind(runs)
    .bind(holders)
    .bind(w.actor)
    .bind(body)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// Tell the people who pay `w.employee`'s open runs that their account changed, one notice per
/// run, linked to it. A run is open until it is paid, issued or void.
///
/// # Errors
/// Database errors, and a grant decision that cannot be made.
pub(super) async fn notify_open_runs(
    tx: &mut Transaction<'_, Postgres>,
    w: &Writer,
) -> Result<(), HrError> {
    let runs = open_runs(tx, w).await?;
    if runs.is_empty() {
        return Ok(());
    }
    let holders = bank_editors(tx, w).await?;
    notify_runs(
        tx,
        w,
        &runs,
        &holders,
        "payroll.bank_account.changed_in_open_run.v1",
    )
    .await
}

/// Tell every Bank edit holder over `w.employee` that the employee reported a change they did not
/// make, linked to the person, and the approvers of each run of theirs not yet paid, linked to it.
///
/// # Errors
/// Database errors, and a grant decision that cannot be made.
pub(super) async fn notify_report(
    tx: &mut Transaction<'_, Postgres>,
    w: &Writer,
) -> Result<(), HrError> {
    let holders = bank_editors(tx, w).await?;
    sqlx::query(
        "INSERT INTO notifications (org_id, recipient_user_id, category, body, link, dedup_key) \
         SELECT $1, h.recipient, 'payroll.bank_account', 'employee.bank_account.reported.v1', \
                jsonb_build_object('type', 'object', 'kind', 'employee', 'id', $2::text), \
                'employee.bank_account.reported:' || $2::text || ':' || to_char(now(), 'YYYYMMDDHH24MISSUS') \
           FROM unnest($3::uuid[]) h(recipient) \
         ON CONFLICT (org_id, recipient_user_id, dedup_key) WHERE dedup_key IS NOT NULL DO NOTHING",
    )
    .bind(w.org)
    .bind(w.employee)
    .bind(&holders)
    .execute(tx.as_mut())
    .await?;
    let runs = open_runs(tx, w).await?;
    if runs.is_empty() {
        return Ok(());
    }
    notify_runs(
        tx,
        w,
        &runs,
        &[],
        "payroll.bank_account.reported_in_open_run.v1",
    )
    .await
}

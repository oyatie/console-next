// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who a setup removal touches: everyone not exited or voided in one of the units it ends, and,
//! for a workplace or legal entity, everyone placed there, former people too (their placement
//! still names it). The read the dialog counts and the write it confirms share this query.

use console_entity_adapter_postgres::setup_removal::RemovedPlace;
use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use crate::HrError;

/// Everyone placed at the removed workplace or legal entity (`$3`, `$4`: the whole entity), and
/// everyone not exited in one of the units it ends (`$2`), in id order.
macro_rules! touched_sql {
    () => {
        "WITH placed AS ( \
           SELECT a.employee_id FROM employment_assignments a \
            WHERE a.org_id = $1 AND a.superseded_at IS NULL AND $3::uuid IS NOT NULL \
              AND (a.workplace_id = $3 OR $4 AND (a.legal_entity_id = $3 \
                   OR a.workplace_id IN (SELECT w.id FROM workplaces w WHERE w.legal_entity_id = $3)))) \
         SELECT e.id, e.exit_on, e.id IN (SELECT employee_id FROM placed) AS placed \
           FROM employees e \
          WHERE e.org_id = $1 AND e.employment_status <> 'VOIDED' \
            AND (e.id IN (SELECT employee_id FROM placed) \
                 OR e.org_unit_id = ANY($2) AND e.merged_into_employee_id IS NULL \
                    AND entity_employment_status_on(entity_today(), e.hire_on, e.exit_on, \
                        e.employment_status) NOT IN ('EXITED', 'VOIDED')) \
          ORDER BY e.id"
    };
}

/// One person the removal touches.
pub(super) struct Touched {
    pub id: Uuid,
    pub exit_on: Option<Date>,
    /// Placed at the removed workplace or legal entity (a department removal places nobody):
    /// only they move or have their registration cancelled; the rest only lose the department.
    pub placed: bool,
}

/// The people the removal touches, in id order; `lock` takes them `FOR UPDATE` (the write).
pub(super) async fn touched(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    place: RemovedPlace,
    units: &[Uuid],
    lock: bool,
) -> Result<Vec<Touched>, HrError> {
    let (placed_at, whole_entity) = match place {
        RemovedPlace::Unit(_) => (None, false),
        RemovedPlace::Workplace(id) => (Some(id), false),
        RemovedPlace::Entity(id) => (Some(id), true),
    };
    let query = if lock {
        sqlx::query_as(concat!(touched_sql!(), " FOR UPDATE OF e"))
    } else {
        sqlx::query_as(touched_sql!())
    };
    let rows: Vec<(Uuid, Option<Date>, bool)> = query
        .bind(org)
        .bind(units)
        .bind(placed_at)
        .bind(whole_entity)
        .fetch_all(tx.as_mut())
        .await?;
    Ok(rows
        .into_iter()
        .map(|(id, exit_on, placed)| Touched {
            id,
            exit_on,
            placed,
        })
        .collect())
}

/// Transfers scheduled into one of the units: they would land in a removed department.
pub(super) async fn scheduled_in(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
    units: &[Uuid],
) -> Result<i64, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT count(*) FROM employee_lifecycle_events \
          WHERE org_id = $1 AND to_org_unit_id = ANY($2) AND state = 'SCHEDULED'",
    )
    .bind(org)
    .bind(units)
    .fetch_one(tx.as_mut())
    .await?)
}

/// Whether an import is applying now: its people are not all written yet.
pub(super) async fn applying(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<bool, HrError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM data_import_runs WHERE org_id = $1 \
           AND apply_job->>'state' IN ('queued', 'applying', 'settling'))",
    )
    .bind(org)
    .fetch_one(tx.as_mut())
    .await?)
}

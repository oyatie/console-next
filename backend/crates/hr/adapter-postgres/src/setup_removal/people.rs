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
/// everyone not exited in one of the units it ends (`$2`), in id order. `placed`: their latest
/// placement is there; `earlier`: only an earlier one is (they have moved elsewhere since).
macro_rules! touched_sql {
    () => {
        "WITH live AS ( \
           SELECT a.employee_id, a.valid_from, a.valid_to, (a.workplace_id = $3 OR $4 AND \
                  (a.legal_entity_id = $3 OR a.workplace_id IN (SELECT w.id FROM workplaces w \
                   WHERE w.org_id = $1 AND w.legal_entity_id = $3))) AS here \
             FROM employment_assignments a \
            WHERE a.org_id = $1 AND a.superseded_at IS NULL AND $3::uuid IS NOT NULL), \
         latest AS ( \
           SELECT DISTINCT ON (employee_id) employee_id, here FROM live \
            ORDER BY employee_id, valid_to IS NULL DESC, valid_from DESC), \
         placed AS (SELECT DISTINCT employee_id FROM live WHERE here) \
         SELECT e.id, e.exit_on, \
                e.id IN (SELECT employee_id FROM latest WHERE here) AS placed, \
                e.id IN (SELECT employee_id FROM placed) \
                  AND e.id NOT IN (SELECT employee_id FROM latest WHERE here) AS earlier \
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
    /// Placed at the removed workplace or legal entity now (a department removal places nobody):
    /// only they move or have their registration cancelled; the rest only lose the department.
    pub placed: bool,
    /// Placed there earlier and elsewhere now: their history there moves with the others, and
    /// cancelling their registration is refused (it would void someone working elsewhere).
    pub earlier: bool,
}

/// A touched person as the query reads them: id, exit date, placed, earlier.
type Row = (Uuid, Option<Date>, bool, bool);

/// The people the removal touches, in id order; `lock` takes them `FOR UPDATE` (the write).
///
/// The lock is its own statement, as the void's person lock is: a statement that waits on a row
/// keeps its pre-wait snapshot for everything but that row, so a transfer committed during the
/// wait would still read as placed here. The classifying read runs after, with a fresh snapshot,
/// and must name exactly the people locked.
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
    let locked: Option<Vec<Row>> = if lock {
        let rows = sqlx::query_as(concat!(touched_sql!(), " FOR UPDATE OF e"))
            .bind(org)
            .bind(units)
            .bind(placed_at)
            .bind(whole_entity)
            .fetch_all(tx.as_mut())
            .await?;
        Some(rows)
    } else {
        None
    };
    let rows: Vec<Row> = sqlx::query_as(touched_sql!())
        .bind(org)
        .bind(units)
        .bind(placed_at)
        .bind(whole_entity)
        .fetch_all(tx.as_mut())
        .await?;
    if let Some(locked) = locked
        && !locked.iter().map(|r| r.0).eq(rows.iter().map(|r| r.0))
    {
        return Err(super::changed());
    }
    Ok(rows
        .into_iter()
        .map(|(id, exit_on, placed, earlier)| Touched {
            id,
            exit_on,
            placed,
            earlier,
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

/// What import work is under way that a removal must wait for: an apply (`import_applying`) or
/// a queued rollback (`import_rollback_queued`), which still needs the people where it put them.
/// Only an applied run's rollback runs, so a queued one on any other run is stale and ignored.
pub(crate) async fn busy(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<Option<&'static str>, HrError> {
    let (applying, rolling_back): (Option<bool>, Option<bool>) = sqlx::query_as(
        "SELECT bool_or(apply_job->>'state' IN ('queued', 'applying', 'settling')), \
                bool_or(status = 'APPLIED' AND rollback_job->>'state' = 'queued') \
           FROM data_import_runs WHERE org_id = $1",
    )
    .bind(org)
    .fetch_one(tx.as_mut())
    .await?;
    Ok(if applying == Some(true) {
        Some("import_applying")
    } else if rolling_back == Some(true) {
        Some("import_rollback_queued")
    } else {
        None
    })
}

/// A legal entity's people moved to `to`: their open employments go there too, and the receiving
/// entity's name becomes the company of those and of the people placed there until now.
pub(super) async fn repoint_employments(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Uuid,
    (from, to): (Uuid, Uuid),
    (people, placed): (&[Uuid], &[Uuid]),
) -> Result<(), HrError> {
    let today = crate::registration_void::today_kst_in(tx).await?;
    let label = console_entity_adapter_postgres::employment_moves::entity_label(
        tx.as_mut(),
        org,
        to,
        today,
    )
    .await
    .map_err(HrError::from_kernel)?
    .ok_or_else(|| HrError::internal("the receiving legal entity has no name on today's date"))?;
    console_ontology_canonical_adapter_postgres::employment::repoint_open_employments_in_tx(
        tx,
        org,
        (from, to),
        &label,
        (people, placed),
    )
    .await?;
    Ok(())
}

/// Former people placed there still inside the worker register period. Before go-live the
/// company's own register is the register of record, so they go without a question; the count
/// is shown and audited.
pub(super) async fn inside_register(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    org: Uuid,
    touched: &[Touched],
) -> Result<i64, HrError> {
    let today = crate::registration_void::today_kst_in(tx).await?;
    let years = crate::registration_void::register_years(tx, org).await?;
    let inside = touched.iter().filter(|p| {
        p.placed
            && console_hr_domain::registration_void::check_setup_delete(
                p.exit_on, today, years, false,
            )
            .is_err()
    });
    Ok(super::count(inside.count()))
}

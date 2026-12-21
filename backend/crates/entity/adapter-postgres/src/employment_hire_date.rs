// SPDX-License-Identifier: LicenseRef-Proprietary
//! A corrected hire date moves the employment's first placement, inside the correction's own
//! transaction (the caller holds the employee row; the no-overlap trigger is the backstop).

use console_kernel_core::KernelError;
use sqlx::PgConnection;
use time::Date;
use uuid::Uuid;

use crate::employment_rows::supersede;

/// (id, from, new start, end, an earlier placement runs on the new start).
type First = (Uuid, Date, Date, Option<Date>, bool);

fn internal(error: sqlx::Error) -> KernelError {
    KernelError::internal(format!("employment assignment write failed: {error}"))
}

/// Moves the first placement of the current employment from `old` to `new`: the live assignment
/// that started on the old hire date (or on its workplace's opening, when later), or with no old
/// hire date the earliest live one (an import without a hire date placed it on its apply day). It
/// is superseded and copied from `new` (or the first day its workplace admits a placement, when
/// later: during setup only an opening a person entered), keeping its end.
/// A superseded row is history and never moves; no such row is a no-op.
///
/// # Errors
/// 422 `hire_date_after_first_placement_end` when that placement ends (a transfer) on or before
/// the new start; 422 `hire_date_overlaps_earlier_placement` when an earlier placement still runs
/// on it; internal on a database fault.
pub async fn follow_hire_date_in_tx(
    conn: &mut PgConnection,
    org: Uuid,
    employee: Uuid,
    actor: Uuid,
    old: Option<Date>,
    new: Date,
) -> Result<(), KernelError> {
    let first: Option<First> = sqlx::query_as(
        "SELECT a.id, a.valid_from, s.start, a.valid_to, \
           COALESCE(CASE WHEN a.valid_to IS NULL OR a.valid_to > s.start THEN EXISTS ( \
             SELECT 1 FROM employment_assignments o WHERE o.org_id = a.org_id \
               AND o.employee_id = a.employee_id AND o.superseded_at IS NULL AND o.id <> a.id \
               AND daterange(o.valid_from, o.valid_to) && daterange(s.start, a.valid_to)) END, false) \
         FROM employment_assignments a \
         CROSS JOIN LATERAL (SELECT GREATEST($4::date, entity_workplace_admits_from(a.workplace_id)) AS start) s \
         WHERE a.org_id = $1 AND a.employee_id = $2 AND a.superseded_at IS NULL \
           AND ($3::date IS NULL OR a.valid_from = GREATEST($3::date, entity_workplace_opens_on(a.workplace_id))) \
         ORDER BY a.valid_from LIMIT 1 FOR UPDATE OF a",
    )
    .bind(org)
    .bind(employee)
    .bind(old)
    .bind(new)
    .fetch_optional(&mut *conn)
    .await
    .map_err(internal)?;
    let Some((id, from, start, end, overlaps)) = first else {
        return Ok(());
    };
    if start == from {
        return Ok(());
    }
    if end.is_some_and(|end| end <= start) {
        return Err(KernelError::validation(
            "the first placement ends on or before the new hire date",
        )
        .with_code("hire_date_after_first_placement_end"));
    }
    if overlaps {
        return Err(KernelError::validation(
            "an earlier placement still runs on the new hire date",
        )
        .with_code("hire_date_overlaps_earlier_placement"));
    }
    supersede(conn, org, id).await?;
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
           valid_from, valid_to, cause, group_transfer_id, employment_id, actor_id, command_id) \
         SELECT org_id, employee_id, legal_entity_id, workplace_id, $3, valid_to, cause, \
           group_transfer_id, employment_id, $4, gen_random_uuid() \
         FROM employment_assignments WHERE org_id = $1 AND id = $2",
    )
    .bind(org)
    .bind(id)
    .bind(start)
    .bind(actor)
    .execute(&mut *conn)
    .await
    .map(drop)
    .map_err(internal)
}

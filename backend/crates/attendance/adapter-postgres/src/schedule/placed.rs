// SPDX-License-Identifier: LicenseRef-Proprietary
//! One person as they are on a day they work here. Somebody who starts next week or left last
//! week is opened like everybody else: as of their first day, or their last.

use sqlx::{Postgres, Transaction};
use time::Date;
use uuid::Uuid;

use super::ScheduleStoreError;
use super::org::{Person, load_roster};

/// The day of each of the person's placements nearest to `$2`, by the roster's own rule: `$2`
/// itself, else the first after it, else the last before it.
const NEAREST_SQL: &str = "SELECT day FROM ( \
       SELECT LEAST(GREATEST($2, a.valid_from, e.hire_on), a.valid_to - 1, e.exit_on) AS day, \
              GREATEST(a.valid_from, e.hire_on) AS first \
       FROM employees e \
       JOIN employment_assignments a ON a.org_id = e.org_id AND a.employee_id = e.id AND a.superseded_at IS NULL \
       WHERE e.id = $1 AND e.merged_into_employee_id IS NULL AND e.employment_status <> 'VOIDED') placed \
     WHERE day >= first ORDER BY day < $2, abs(day - $2) LIMIT 1";

/// The person on the day nearest to `date` they are placed, and that day.
pub(super) async fn person_near(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
    date: Date,
) -> Result<Option<(Date, Person)>, ScheduleStoreError> {
    let day: Option<Date> = sqlx::query_scalar(NEAREST_SQL)
        .bind(id)
        .bind(date)
        .fetch_optional(tx.as_mut())
        .await?;
    let Some(day) = day else {
        return Ok(None);
    };
    let person = load_roster(tx, day, Some(id)).await?.pop();
    Ok(person.map(|p| (day, p)))
}

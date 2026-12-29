// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a recorded move says of the days before it: the department the person was in when it was
//! recorded. Setup, imports and corrections change that department without a date, so for those
//! days it knows more than the dated history does.

use std::collections::HashMap;

use sqlx::{Postgres, Transaction};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow)]
pub(crate) struct Move {
    employee_id: Uuid,
    moved_on: Date,
    recorded_at: OffsetDateTime,
    from_org_unit_id: Option<Uuid>,
}

/// The department held on `date` by the first move recorded of those after it. `None` when there
/// is no such move, or when one recorded since then has dated the department of that day itself.
pub(crate) fn left_after(moves: &[Move], date: Date) -> Option<Option<Uuid>> {
    let next = moves
        .iter()
        .filter(|m| m.moved_on > date)
        .min_by_key(|m| (m.recorded_at, m.moved_on))?;
    let dated_since = moves
        .iter()
        .any(|m| m.moved_on <= date && m.recorded_at > next.recorded_at);
    (!dated_since).then_some(next.from_org_unit_id)
}

/// The changes `employee_department_spans` reads, but for a hire, which leaves no department, and for
/// the act that gave a person with no department their first placement, or its correction: placed from
/// the hire date on, they were at that department on the days before the act too.
/// `$1` is today. A move planned ahead takes what it left from the day it was applied.
const MOVES_SQL: &str = "WITH RECURSIVE first_acts AS ( \
       SELECT a.org_id, a.command_id AS id FROM employment_assignments a \
       WHERE a.cause IN ('HIRE', 'SETUP_BIND') AND ($2::uuid[] IS NULL OR a.employee_id = ANY($2)) \
       UNION SELECT l.org_id, l.id FROM employee_lifecycle_events l \
         JOIN first_acts p ON l.org_id = p.org_id AND l.voids_event_id = p.id) \
     SELECT h.employee_id, entity_try_iso_date(h.effective_date) AS moved_on, \
       COALESCE(h.applied_at, h.created_at) AS recorded_at, h.from_org_unit_id \
     FROM employee_lifecycle_events h \
     WHERE h.state = 'APPLIED' AND h.event_type NOT IN ('RESCIND', 'ONBOARD', 'REHIRE') \
       AND CASE WHEN h.to_org_unit_id IS NULL THEN h.to_org_unit IS DISTINCT FROM h.from_org_unit \
                ELSE h.to_org_unit_id IS DISTINCT FROM h.from_org_unit_id END \
       AND entity_try_iso_date(h.effective_date) <= $1 AND ($2::uuid[] IS NULL OR h.employee_id = ANY($2)) \
       AND (h.from_org_unit_id IS NOT NULL OR NOT EXISTS (SELECT 1 FROM first_acts p WHERE p.org_id = h.org_id AND p.id = h.id)) \
       AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v \
                       WHERE v.org_id = h.org_id AND v.voids_event_id = h.id AND v.state = 'APPLIED')";

/// Each person's moves up to `today`.
pub(crate) async fn load_moves(
    tx: &mut Transaction<'_, Postgres>,
    today: Date,
    only: Option<&[Uuid]>,
) -> Result<HashMap<Uuid, Vec<Move>>, sqlx::Error> {
    let rows: Vec<Move> = sqlx::query_as(MOVES_SQL)
        .bind(today)
        .bind(only)
        .fetch_all(tx.as_mut())
        .await?;
    let mut moves: HashMap<Uuid, Vec<Move>> = HashMap::new();
    for row in rows {
        moves.entry(row.employee_id).or_default().push(row);
    }
    Ok(moves)
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::{date, datetime};

    #[test]
    fn a_move_recorded_after_a_later_one_dates_only_the_days_from_it() {
        let [first, second, third] = [1, 2, 3].map(Uuid::from_u128);
        let moved = |moved_on, recorded_at, left| Move {
            employee_id: Uuid::nil(),
            moved_on,
            recorded_at,
            from_org_unit_id: Some(left),
        };
        // From the first department to the second on the 26th; then, recorded only after that and
        // so leaving the second, to the third on the 8th.
        let mut moves = vec![moved(
            date!(2026 - 10 - 26),
            datetime!(2026-10-26 09:00 UTC),
            first,
        )];
        assert_eq!(left_after(&moves, date!(2026 - 10 - 25)), Some(Some(first)));
        assert_eq!(left_after(&moves, date!(2026 - 10 - 26)), None);
        moves.push(moved(
            date!(2026 - 10 - 08),
            datetime!(2026-10-27 09:00 UTC),
            second,
        ));
        assert_eq!(left_after(&moves, date!(2026 - 10 - 07)), Some(Some(first)));
        // The dated history has the third from the 8th on.
        assert_eq!(left_after(&moves, date!(2026 - 10 - 08)), None);
        moves.push(moved(
            date!(2026 - 11 - 02),
            datetime!(2026-11-02 09:00 UTC),
            third,
        ));
        assert_eq!(left_after(&moves, date!(2026 - 10 - 27)), Some(Some(third)));
    }
}

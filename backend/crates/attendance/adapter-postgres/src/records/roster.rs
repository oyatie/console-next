//! Dated workplace, department and crew memberships used by attendance records.

use std::collections::BTreeMap;

use sqlx::{Postgres, Row, Transaction};
use time::Date;
use uuid::Uuid;

use super::{BoardReadAccess, BoardReadTarget};
use crate::schedule::ScheduleStoreError;
use crate::schedule::moves::{Move, left_after, load_moves};
use crate::schedule::org::Person;

#[derive(Debug, Clone)]
struct Span<T> {
    from: Date,
    to: Option<Date>,
    value: T,
}

impl<T> Span<T> {
    fn covers(&self, date: Date) -> bool {
        self.from <= date && self.to.is_none_or(|t| date < t)
    }
}

fn covering<T: Copy>(spans: &[Span<T>], date: Date) -> Option<T> {
    spans.iter().find(|s| s.covers(date)).map(|s| s.value)
}

#[derive(Debug, Clone)]
pub(crate) struct Member {
    pub id: Uuid,
    pub number: Option<String>,
    pub name: String,
    pub unit: Option<Uuid>,
    pub current_workplace: Option<Uuid>,
    hire_on: Option<Date>,
    exit_on: Option<Date>,
    places: Vec<Span<(Option<Uuid>, Option<Uuid>)>>,
    crews: Vec<Span<Uuid>>,
    departments: Vec<Span<Option<Uuid>>>,
    moves: Vec<Move>,
    today: Date,
}

impl Member {
    /// The department held on `date`: the one the next move left, else the dated one. The period
    /// that covers today reads the employee's own record, which setup and corrections change
    /// without a dated event; so does a day no period covers.
    fn unit_on(&self, date: Date) -> Option<Uuid> {
        if let Some(left) = left_after(&self.moves, date) {
            return left;
        }
        match self.departments.iter().find(|s| s.covers(date)) {
            Some(period) if !period.covers(self.today) => period.value,
            _ => self.unit,
        }
    }

    pub(crate) fn setting_entities(&self) -> impl Iterator<Item = Option<Uuid>> + '_ {
        self.places.iter().map(|span| span.value.0)
    }

    /// Intersect each assignment with the department intervals the reader may
    /// see. Never substitute today's department for an unknown historical owner.
    /// The person card requires the entire employed portion of each assignment.
    pub(super) fn restrict_to_grants(
        &mut self,
        access: &BoardReadAccess,
        first: Date,
        last: Date,
        whole_month: bool,
    ) -> Result<bool, ScheduleStoreError> {
        let department = |unit: Option<Uuid>, workplace: Option<Uuid>| match (unit, workplace) {
            (Some(unit), Some(workplace)) => {
                access(BoardReadTarget::Department { unit, workplace })
            }
            _ => Ok(false),
        };
        if !access(BoardReadTarget::Person {
            workplace: self.current_workplace,
        })? && !department(self.unit, self.current_workplace)?
        {
            return Ok(false);
        }
        let mut allowed = Vec::with_capacity(self.places.len());
        for span in self.places.drain(..) {
            let workplace = span.value.1;
            if access(BoardReadTarget::Person { workplace })? {
                allowed.push(span);
                continue;
            }
            let start = first.max(span.from).max(self.hire_on.unwrap_or(first));
            let end = last
                .min(self.exit_on.unwrap_or(last))
                .next_day()
                .ok_or(ScheduleStoreError::Corrupt("roster date"))?;
            let end = end.min(span.to.unwrap_or(end));
            let mut covered_until = start;
            for owner in &self.departments {
                let from = start.max(owner.from);
                let until = end.min(owner.to.unwrap_or(end));
                if from >= until || !department(owner.value, workplace)? {
                    continue;
                }
                if whole_month && from > covered_until {
                    return Ok(false);
                }
                covered_until = until;
                allowed.push(Span {
                    from,
                    to: Some(until),
                    value: span.value,
                });
            }
            if whole_month && covered_until < end {
                return Ok(false);
            }
        }
        self.places = allowed;
        Ok(!self.places.is_empty())
    }

    /// The person as placed on `date`, or nobody when not employed there. Every reader and
    /// the month close judge a day by the department, workplace and crew held on it.
    pub fn on(&self, date: Date) -> Option<Person> {
        if self.hire_on.is_some_and(|h| date < h) || self.exit_on.is_some_and(|x| date > x) {
            return None;
        }
        let (legal_entity_id, workplace_id) = covering(&self.places, date)?;
        Some(Person {
            id: self.id,
            number: self.number.clone(),
            name: self.name.clone(),
            legal_entity_id,
            workplace_id,
            unit: self.unit_on(date),
            crew: covering(&self.crews, date),
        })
    }
}

/// The current workplace is where the employee directory places a person: today's, or the last
/// one held for someone who has left, so a reader who had them keeps the days they worked.
const PEOPLE_SQL: &str = "SELECT e.id, e.employee_number, \
     CASE WHEN $5 THEN COALESCE(console_employee_facts(e.org_id, e.id)->>'legal_name', '') ELSE '' END AS name, \
     e.org_unit_id, e.hire_on, e.exit_on, \
     a.legal_entity_id, a.workplace_id, a.valid_from, a.valid_to, live.workplace_id AS current_workplace \
     FROM employees e JOIN employment_assignments a ON a.org_id = e.org_id AND a.employee_id = e.id \
      AND a.superseded_at IS NULL AND a.valid_from <= $2 AND (a.valid_to IS NULL OR a.valid_to > $1) \
     LEFT JOIN LATERAL (SELECT x.workplace_id FROM employment_assignments x \
       WHERE x.org_id = e.org_id AND x.employee_id = e.id AND x.superseded_at IS NULL \
         AND x.valid_from <= LEAST($4, e.exit_on) AND (x.valid_to IS NULL OR x.valid_to > $4 OR e.exit_on < $4) \
       ORDER BY x.valid_from DESC LIMIT 1) live ON true \
     WHERE e.merged_into_employee_id IS NULL AND e.employment_status <> 'VOIDED' \
       AND (e.hire_on IS NULL OR e.hire_on <= $2) AND (e.exit_on IS NULL OR e.exit_on >= $1) \
       AND ($3::uuid[] IS NULL OR e.id = ANY($3)) \
     ORDER BY e.employee_number NULLS LAST, name, e.id, a.valid_from";
const CREWS_SQL: &str = "SELECT employee_id, crew_id, valid_from, valid_to FROM attendance_crew_members \
     WHERE valid_from <= $2 AND (valid_to IS NULL OR valid_to > $1) AND ($3::uuid[] IS NULL OR employee_id = ANY($3))";
const DEPARTMENTS_SQL: &str = "SELECT employee_id, unit_id, valid_from, valid_to FROM employee_department_spans \
     WHERE valid_from <= $2 AND (valid_to IS NULL OR valid_to > $1) AND ($3::uuid[] IS NULL OR employee_id = ANY($3)) \
     ORDER BY employee_id, valid_from";

/// Everyone employed at some point of [first, last], in employee number order.
pub(crate) async fn load_members(
    tx: &mut Transaction<'_, Postgres>,
    first: Date,
    last: Date,
    only: Option<&[Uuid]>,
) -> Result<Vec<Member>, ScheduleStoreError> {
    load(tx, first, last, only, true).await
}

/// The same people without their names, whose lookup takes most of the time for a whole company.
pub(crate) async fn load_unnamed(
    tx: &mut Transaction<'_, Postgres>,
    first: Date,
    last: Date,
    only: Option<&[Uuid]>,
) -> Result<Vec<Member>, ScheduleStoreError> {
    load(tx, first, last, only, false).await
}

async fn load(
    tx: &mut Transaction<'_, Postgres>,
    first: Date,
    last: Date,
    only: Option<&[Uuid]>,
    named: bool,
) -> Result<Vec<Member>, ScheduleStoreError> {
    let only: Option<Vec<Uuid>> = only.map(<[Uuid]>::to_vec);
    let today = crate::schedule::universe::today_kst();
    let rows = sqlx::query(PEOPLE_SQL)
        .bind(first)
        .bind(last)
        .bind(&only)
        .bind(today)
        .bind(named)
        .fetch_all(tx.as_mut())
        .await?;
    let mut moves = load_moves(tx, today, only.as_deref()).await?;
    let mut order: Vec<Uuid> = Vec::new();
    let mut by_id: BTreeMap<Uuid, Member> = BTreeMap::new();
    for r in rows {
        let id: Uuid = r.try_get("id")?;
        let place = Span {
            from: r.try_get("valid_from")?,
            to: r.try_get("valid_to")?,
            value: (r.try_get("legal_entity_id")?, r.try_get("workplace_id")?),
        };
        if let Some(m) = by_id.get_mut(&id) {
            m.places.push(place);
            continue;
        }
        order.push(id);
        by_id.insert(
            id,
            Member {
                id,
                number: r.try_get("employee_number")?,
                name: r.try_get("name")?,
                unit: r.try_get("org_unit_id")?,
                current_workplace: r.try_get("current_workplace")?,
                hire_on: r.try_get("hire_on")?,
                exit_on: r.try_get("exit_on")?,
                places: vec![place],
                crews: Vec::new(),
                departments: Vec::new(),
                moves: moves.remove(&id).unwrap_or_default(),
                today,
            },
        );
    }
    for r in sqlx::query(CREWS_SQL)
        .bind(first)
        .bind(last)
        .bind(&only)
        .fetch_all(tx.as_mut())
        .await?
    {
        let id: Uuid = r.try_get("employee_id")?;
        if let Some(m) = by_id.get_mut(&id) {
            m.crews.push(Span {
                from: r.try_get("valid_from")?,
                to: r.try_get("valid_to")?,
                value: r.try_get("crew_id")?,
            });
        }
    }
    // Unassigned periods are explicit nulls.
    for r in sqlx::query(DEPARTMENTS_SQL)
        .bind(first)
        .bind(last)
        .bind(&only)
        .fetch_all(tx.as_mut())
        .await?
    {
        if let Some(member) = by_id.get_mut(&r.try_get::<Uuid, _>("employee_id")?) {
            member.departments.push(Span {
                from: r.try_get("valid_from")?,
                to: r.try_get("valid_to")?,
                value: r.try_get("unit_id")?,
            });
        }
    }
    Ok(order
        .into_iter()
        .filter_map(|id| by_id.remove(&id))
        .collect())
}

/// The caller's own employee record, whose attendance they may read but not write.
pub(crate) async fn own_employee(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
) -> Result<Option<Uuid>, ScheduleStoreError> {
    Ok(
        sqlx::query_scalar("SELECT employee_id FROM users WHERE id = $1")
            .bind(user)
            .fetch_optional(tx.as_mut())
            .await?
            .flatten(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::macros::date;

    #[test]
    fn a_member_is_placed_by_the_assignment_covering_the_day() {
        let (a, b, crew) = (Uuid::from_u128(1), Uuid::from_u128(2), Uuid::from_u128(3));
        let m = Member {
            id: Uuid::from_u128(9),
            number: None,
            name: "x".into(),
            unit: None,
            current_workplace: Some(b),
            hire_on: Some(date!(2026 - 01 - 02)),
            exit_on: Some(date!(2026 - 10 - 20)),
            places: vec![
                Span {
                    from: date!(2026 - 01 - 02),
                    to: Some(date!(2026 - 10 - 10)),
                    value: (None, Some(a)),
                },
                Span {
                    from: date!(2026 - 10 - 10),
                    to: None,
                    value: (None, Some(b)),
                },
            ],
            departments: Vec::new(),
            moves: Vec::new(),
            today: date!(2026 - 10 - 20),
            crews: vec![Span {
                from: date!(2026 - 10 - 12),
                to: None,
                value: crew,
            }],
        };
        assert_eq!(m.on(date!(2026 - 10 - 09)).unwrap().workplace_id, Some(a));
        let p = m.on(date!(2026 - 10 - 12)).unwrap();
        assert_eq!((p.workplace_id, p.crew), (Some(b), Some(crew)));
        assert!(m.on(date!(2026 - 10 - 21)).is_none(), "after 퇴직");
        assert!(m.on(date!(2026 - 01 - 01)).is_none(), "before 입사");
    }

    #[test]
    fn a_day_belongs_to_the_department_held_on_it() {
        let [head, first, second] = [1, 2, 3].map(Uuid::from_u128);
        fn span<T>(from: Date, to: Option<Date>, value: T) -> Span<T> {
            Span { from, to, value }
        }
        let mut m = Member {
            id: Uuid::from_u128(9),
            number: None,
            name: "x".into(),
            unit: Some(head),
            current_workplace: None,
            hire_on: None,
            exit_on: None,
            places: vec![span(date!(2026 - 01 - 01), None, (None, None))],
            crews: Vec::new(),
            departments: vec![
                span(
                    date!(2026 - 03 - 01),
                    Some(date!(2026 - 05 - 01)),
                    Some(first),
                ),
                span(date!(2026 - 05 - 01), Some(date!(2026 - 06 - 01)), None),
                span(
                    date!(2026 - 06 - 01),
                    Some(date!(2026 - 12 - 01)),
                    Some(first),
                ),
                span(date!(2026 - 12 - 01), None, Some(second)),
            ],
            moves: Vec::new(),
            today: date!(2026 - 10 - 20),
        };
        let on = |date| m.on(date).unwrap().unit;
        assert_eq!(on(date!(2026 - 04 - 30)), Some(first));
        assert_eq!(
            on(date!(2026 - 05 - 01)),
            None,
            "recorded as in no department"
        );
        assert_eq!(
            on(date!(2026 - 12 - 01)),
            Some(second),
            "a move already recorded ahead"
        );
        // Setup and corrections change the employee's record alone, for the period they are in.
        assert_eq!(on(date!(2026 - 06 - 01)), Some(head));
        assert_eq!(
            on(date!(2026 - 02 - 01)),
            Some(head),
            "no history that early"
        );
        m.departments.clear();
        assert_eq!(m.on(date!(2026 - 04 - 30)).unwrap().unit, Some(head));
    }
}

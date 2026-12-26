// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which leave requests a viewer meets, in which box, and who else in the unit is away.
use super::leave_other_days::{ANSWER_AWAITED_SQL, MOVED_SQL};
use super::*;
use console_leave_adapter_postgres::decisions::{DecisionScope, other_days::OTHER_DAYS_SQL};
use serde_json::json;
use sqlx::{Postgres, QueryBuilder, Transaction};
use std::collections::BTreeMap;
use time::Date;

type Tx<'a> = Transaction<'a, Postgres>;

/// The part of a page query a leave request can match.
#[derive(Default)]
pub(super) struct Filter<'a> {
    pub box_name: &'a str,
    pub search: Option<&'a str>,
    pub id: Option<Uuid>,
    pub after: Option<(OffsetDateTime, Uuid)>,
    pub limit: i64,
}

#[derive(sqlx::FromRow)]
pub(super) struct LeaveRow {
    pub id: Uuid,
    /// The box the list shows the request in; empty for a request the viewer may decide on but
    /// that somebody else has already decided.
    pub box_name: String,
    pub in_scope: bool,
    pub requester: bool,
    pub participant: bool,
    pub same_person: bool,
    pub bound: bool,
    pub created_at: OffsetDateTime,
    /// Where the row stands in its box: the latest first.
    pub sort_at: OffsetDateTime,
    pub document_no: String,
    pub status: String,
    pub request_version: i64,
    pub leave_type: String,
    pub partial_day_period: Option<String>,
    pub start_date: Date,
    pub end_date: Date,
    pub branch_id: Uuid,
    pub subject_employee_id: Uuid,
    pub requester_user_id: Uuid,
    pub name: String,
    pub workplace: Option<String>,
    pub unit: Option<String>,
    pub charge_micros: Option<i64>,
    pub remaining_micros: Option<i64>,
    pub resolved_by_viewer: bool,
    /// A person set the charge, so it is not computed again.
    pub charge_by_hand: bool,
    pub date_charges: Option<sqlx::types::Json<Vec<console_leave_domain::LeaveDateCharge>>>,
    pub period_closed: bool,
    pub decided_by_name: Option<String>,
    pub decided_at: Option<OffsetDateTime>,
    pub decision_comment: Option<String>,
    pub unit_headcount: Option<i64>,
    pub others_away: Option<i64>,
    pub other_days: Option<sqlx::types::Json<Value>>,
    pub moved_from: Option<sqlx::types::Json<Value>>,
    pub moved_to: Option<sqlx::types::Json<Value>>,
}

/// An id begins with the time it was made, which requests of the same hours share; its end tells them apart.
pub(super) const DOCUMENT_NO: &str =
    "'LV-' || to_char(lr.start_date, 'YYYY-MM') || '-' || upper(right(lr.id::text, 6))";

/// A teammate `te` of the employee `e`: the same unit, or the same unit name where neither is linked.
macro_rules! same_unit {
    () => {
        "(te.org_unit_id = e.org_unit_id OR (te.org_unit_id IS NULL AND e.org_unit_id IS NULL \
          AND NULLIF(btrim(te.org_unit), '') = NULLIF(btrim(e.org_unit), '')))"
    };
}

/// Every request the viewer may meet, each in the one box it belongs to. A request that starts after
/// the person's last day of work asks nothing of anyone, so it waits in no box. Who two accounts
/// belong to is looked up for pending requests alone: one approver has decided thousands.
fn candidates(
    query: &mut QueryBuilder<Postgres>,
    p: &Principal,
    scope: &DecisionScope,
    filter: &Filter<'_>,
) {
    let viewer = *p.user_id.as_uuid();
    // The boxes of all sources read latest first. What waits for a decision is wanted soonest first,
    // so its first day stands mirrored at a distant one; that also keeps it above the other sources.
    // Of two on one day, whoever asked first stands first, as on Home: the filing time takes less than a day off.
    let sort_at = if filter.box_name == "pending" {
        "TIMESTAMPTZ 'epoch' + (DATE '2200-01-01' - lr.start_date) * INTERVAL '1 day' \
         - extract(epoch FROM lr.created_at) / 100000 * INTERVAL '1 second'"
    } else {
        "lr.created_at"
    };
    query.push(format!(
        "WITH candidate AS (SELECT lr.id, lr.created_at, {sort_at} AS sort_at, "
    ));
    query.push("d.*, CASE \
        WHEN d.requester AND lr.status = 'pending' THEN 'requested' \
        WHEN d.requester OR d.participant THEN 'completed' \
        WHEN lr.status = 'pending' AND d.in_scope AND NOT people.same_person \
             AND (e.exit_on IS NULL OR lr.start_date <= e.exit_on) THEN 'pending' \
        ELSE '' END AS box_name, people.same_person, people.bound \
        FROM leave_requests lr \
        JOIN person_employees_current e ON e.org_id = lr.org_id AND e.id = lr.subject_employee_id \
        LEFT JOIN employment_resolved_assignments ea ON ea.org_id = e.org_id AND ea.employee_id = e.id \
        CROSS JOIN LATERAL (SELECT lr.requester_user_id = ");
    query.push_bind(viewer);
    query.push(" AS requester, COALESCE(lr.decided_by = ");
    query.push_bind(viewer);
    query.push(", false) AS participant, ");
    scope.push(query, "lr.branch_id");
    query.push(
        " AS in_scope) d CROSS JOIN LATERAL (SELECT \
        COALESCE(bool_or(p.maker_person = p.checker_person), false) AS same_person, \
        COALESCE(bool_or(p.maker_person IS NOT NULL AND p.checker_person IS NOT NULL), false) AS bound \
        FROM (SELECT 1 WHERE lr.status = 'pending') undecided \
        CROSS JOIN LATERAL console_decision_people(lr.org_id, lr.requester_user_id, ",
    );
    query.push_bind(viewer);
    query.push(") p) people WHERE lr.org_id = ");
    query.push_bind(*p.org_id.as_uuid());
    query.push(" AND (d.requester OR d.participant OR d.in_scope)");
    if let Some(id) = filter.id {
        query.push(" AND lr.id = ").push_bind(id);
    } else {
        // Decided requests of other people are read one at a time, never listed.
        query.push(" AND (d.requester OR d.participant OR lr.status = 'pending')");
    }
    if matches!(filter.box_name, "pending" | "requested") {
        query.push(" AND lr.status = 'pending'");
    }
    if let Some(search) = filter.search.map(str::trim).filter(|s| !s.is_empty()) {
        query.push(format!(
            " AND strpos(lower(e.name || ' ' || {DOCUMENT_NO} || ' ' || lr.start_date), lower("
        ));
        query.push_bind(search.to_owned()).push(")) > 0");
    }
    query.push(") ");
}

/// One undecided request, as Home lists it.
#[derive(sqlx::FromRow)]
pub(crate) struct PendingLeave {
    pub id: Uuid,
    pub created_at: OffsetDateTime,
    pub document_no: String,
    pub name: String,
    pub subject_employee_id: Uuid,
    pub leave_type: String,
    pub partial_day_period: Option<String>,
    pub start_date: Date,
    pub end_date: Date,
    /// Read for whoever decides: their turn comes back with the answer, or without one in time.
    #[sqlx(default)]
    pub answer_awaited: bool,
    /// What an approver asked about its days.
    pub other_days: Option<sqlx::types::Json<Value>>,
}

impl PendingLeave {
    /// Leave is decided by the end of its first day in Korea; past it, the approvals list marks it as begun.
    pub(crate) const fn due(&self) -> OffsetDateTime {
        self.start_date
            .with_time(time::Time::MAX)
            .assume_offset(time::macros::offset!(+9))
    }

    /// What was asked about its days, until the applicant answers.
    pub(crate) fn question(&self) -> Option<&Value> {
        let asked = &self.other_days.as_ref()?.0;
        (asked["kept"] == false).then_some(asked)
    }
}

pub(crate) async fn pending(
    tx: &mut Tx<'_>,
    p: &Principal,
) -> Result<Vec<PendingLeave>, KernelError> {
    let scope = DecisionScope::load(tx, p.org_id, p.user_id)
        .await
        .map_err(db)?;
    let mut query = QueryBuilder::new("");
    let waiting = Filter {
        box_name: "pending",
        ..Filter::default()
    };
    candidates(&mut query, p, &scope, &waiting);
    query.push(format!(
        "SELECT lr.id, lr.created_at, {DOCUMENT_NO} AS document_no, e.name, lr.subject_employee_id, \
         lr.leave_type, lr.partial_day_period, lr.start_date, lr.end_date, \
         {ANSWER_AWAITED_SQL} AS answer_awaited, {OTHER_DAYS_SQL} AS other_days FROM candidate c \
         JOIN leave_requests lr ON lr.id = c.id \
         JOIN person_employees_current e ON e.org_id = lr.org_id AND e.id = lr.subject_employee_id \
         WHERE c.box_name = 'pending'"
    ));
    query
        .build_query_as()
        .fetch_all(tx.as_mut())
        .await
        .map_err(db)
}

pub(super) async fn counts(
    tx: &mut Tx<'_>,
    p: &Principal,
    scope: &DecisionScope,
    search: Option<&str>,
) -> Result<BTreeMap<String, i64>, sqlx::Error> {
    let mut query = QueryBuilder::new("");
    candidates(
        &mut query,
        p,
        scope,
        &Filter {
            search,
            ..Filter::default()
        },
    );
    query.push("SELECT box_name, count(*) FROM candidate GROUP BY box_name");
    let rows: Vec<(String, i64)> = query.build_query_as().fetch_all(tx.as_mut()).await?;
    Ok(rows.into_iter().collect())
}

pub(super) async fn rows(
    tx: &mut Tx<'_>,
    p: &Principal,
    scope: &DecisionScope,
    filter: &Filter<'_>,
) -> Result<Vec<LeaveRow>, sqlx::Error> {
    let mut query = QueryBuilder::new("");
    candidates(&mut query, p, scope, filter);
    query.push(", page AS (SELECT * FROM candidate WHERE true");
    if filter.id.is_none() {
        query
            .push(" AND box_name = ")
            .push_bind(filter.box_name.to_owned());
    }
    if let Some((at, id)) = filter.after {
        query.push(" AND (sort_at, id) < (").push_bind(at);
        query.push(", ").push_bind(id).push(")");
    }
    query
        .push(" ORDER BY sort_at DESC, id DESC LIMIT ")
        .push_bind(filter.limit);
    query.push(format!(") SELECT c.*, {DOCUMENT_NO} AS document_no, lr.status, lr.request_version, lr.leave_type, \
        lr.partial_day_period, lr.start_date, lr.end_date, lr.branch_id, lr.subject_employee_id, \
        lr.requester_user_id, {OTHER_DAYS_SQL} AS other_days, {MOVED_SQL}, e.name, b.name AS workplace, \
        COALESCE(NULLIF(btrim(ou.name), ''), NULLIF(btrim(e.org_unit), '')) AS unit, \
        CASE WHEN lr.charge_state = 'resolved' THEN (lr.charge_units * 1000000)::bigint END AS charge_micros, \
        (e.leave_remaining * 1000000)::bigint AS remaining_micros, \
        COALESCE(res.resolved_by = "));
    query.push_bind(*p.user_id.as_uuid());
    query.push(concat!(", false) AS resolved_by_viewer, \
        COALESCE(res.resolution_origin = 'manual', false) AS charge_by_hand, res.date_charges, \
        CASE WHEN lr.status = 'pending' THEN leave_period_closed(lr.org_id, e.id, lr.branch_id, lr.start_date, lr.end_date) \
             ELSE false END AS period_closed, \
        decider.display_name AS decided_by_name, lr.decided_at, lr.decision_comment, \
        team.headcount AS unit_headcount, team.away AS others_away \
        FROM page c JOIN leave_requests lr ON lr.id = c.id \
        JOIN person_employees_current e ON e.org_id = lr.org_id AND e.id = lr.subject_employee_id \
        LEFT JOIN branches b ON b.org_id = lr.org_id AND b.id = lr.branch_id \
        LEFT JOIN leave_charge_resolutions res ON res.org_id = lr.org_id AND res.id = lr.current_charge_resolution_id \
        LEFT JOIN person_accounts_current decider ON decider.org_id = lr.org_id AND decider.id = lr.decided_by \
        LEFT JOIN LATERAL (SELECT r.attributes->>'name' AS name FROM org_unit_revisions r \
            WHERE r.org_id = e.org_id AND r.org_unit_id = e.org_unit_id ORDER BY r.version DESC LIMIT 1) ou ON true \
        LEFT JOIN LATERAL (SELECT count(*) AS headcount, count(*) FILTER (WHERE te.id <> e.id AND EXISTS ( \
              SELECT 1 FROM leave_requests o WHERE o.org_id = te.org_id AND o.subject_employee_id = te.id \
                AND o.status IN ('pending', 'approved') AND o.start_date <= lr.end_date AND o.end_date >= lr.start_date)) AS away \
            FROM person_employees_current te WHERE te.org_id = e.org_id AND te.merged_into_employee_id IS NULL \
              AND te.employment_status = 'ACTIVE' AND ", same_unit!(), ") team ON team.headcount > 0 \
        ORDER BY c.sort_at DESC, c.id DESC"));
    query.build_query_as().fetch_all(tx.as_mut()).await
}

/// Teammates away on any of the request's days that the viewer may also decide for, by first day.
pub(super) async fn others(
    tx: &mut Tx<'_>,
    p: &Principal,
    scope: &DecisionScope,
    row: &LeaveRow,
) -> Result<Vec<Value>, sqlx::Error> {
    type Other = (String, String, Option<String>, Date, Date, String);
    let mut query = QueryBuilder::new(
        "SELECT e.name, o.leave_type, o.partial_day_period, o.start_date, o.end_date, o.status \
         FROM leave_requests o \
         JOIN person_employees_current e ON e.org_id = o.org_id AND e.id = o.subject_employee_id \
         LEFT JOIN employment_resolved_assignments ea ON ea.org_id = e.org_id AND ea.employee_id = e.id \
         JOIN person_employees_current te ON te.org_id = o.org_id AND te.id = ",
    );
    query.push_bind(row.subject_employee_id);
    query.push(concat!(
        " WHERE e.id <> te.id AND e.employment_status = 'ACTIVE' AND ",
        same_unit!(),
        " AND o.status IN ('pending', 'approved') AND o.org_id = "
    ));
    query.push_bind(*p.org_id.as_uuid());
    query.push(" AND o.start_date <= ").push_bind(row.end_date);
    query.push(" AND o.end_date >= ").push_bind(row.start_date);
    query.push(" AND ");
    scope.push(&mut query, "o.branch_id");
    query.push(" ORDER BY o.start_date, e.name, o.id");
    let found: Vec<Other> = query.build_query_as().fetch_all(tx.as_mut()).await?;
    Ok(found
        .into_iter()
        .map(|(name, kind, period, start, end, status)| {
            json!({ "name": name, "leave_type": kind, "partial_day_period": period,
                    "start_date": start.to_string(), "end_date": end.to_string(), "status": status })
        })
        .collect())
}

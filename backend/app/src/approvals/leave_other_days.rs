// SPDX-License-Identifier: LicenseRef-Proprietary
//! Another day for leave that waits, as documents and lists tell it, and whose answer it still needs.
use super::leave_query::PendingLeave;
use super::*;
use console_leave_adapter_postgres::decisions::other_days::OTHER_DAYS_SQL;
use sqlx::types::Json;
use sqlx::{Postgres, QueryBuilder, Transaction};

/// Whether the applicant of the request `r` can still be asked: once, before its first day is over, and
/// only while they could answer.
pub(super) const ASKABLE_SQL: &str = "r.other_days_asked_at IS NULL \
     AND r.start_date >= (now() AT TIME ZONE 'Asia/Seoul')::date \
     AND leave_applicant_can_answer(r.org_id, r.id)";

/// Whether it is the applicant's turn in the request `lr`: they were asked and can answer, and a working day
/// before the leave is still to come. On the last one whoever decides goes on without them.
pub(super) const ANSWER_AWAITED_SQL: &str = "CASE \
     WHEN lr.other_days_asked_at IS NULL OR lr.other_days_kept_at IS NOT NULL THEN false \
     ELSE leave_applicant_can_answer(lr.org_id, lr.id) AND EXISTS ( \
         SELECT 1 FROM generate_series((now() AT TIME ZONE 'Asia/Seoul')::date + 1, lr.start_date - 1, INTERVAL '1 day') day \
          WHERE extract(isodow FROM day) < 6 \
            AND NOT EXISTS (SELECT 1 FROM attendance_public_holidays h WHERE h.holiday_date = day::date)) END";

/// The request `lr` replaces, with who had asked for another day, and the one that replaced it.
pub(super) const MOVED_SQL: &str = "(SELECT jsonb_build_object('start_date', o.start_date, 'end_date', o.end_date, \
         'asked_by', (SELECT a.display_name FROM person_accounts_current a WHERE a.id = o.other_days_asked_by)) \
        FROM leave_requests o WHERE o.org_id = lr.org_id AND o.id = lr.moved_from) AS moved_from, \
     (SELECT jsonb_build_object('id', 'leave:' || n.id, 'start_date', n.start_date, 'end_date', n.end_date) \
        FROM leave_requests n WHERE n.org_id = lr.org_id AND n.moved_from = lr.id) AS moved_to";

/// One undecided request of the caller's own, with what an approver asked about its days.
#[derive(sqlx::FromRow)]
pub(crate) struct OwnLeave {
    #[sqlx(flatten)]
    pub leave: PendingLeave,
    pub asked_at: Option<OffsetDateTime>,
    pub other_days: Option<Json<Value>>,
}

pub(crate) async fn own(
    tx: &mut Transaction<'_, Postgres>,
    p: &Principal,
) -> Result<Vec<OwnLeave>, KernelError> {
    let mut query = QueryBuilder::new(format!(
        "SELECT lr.id, lr.created_at, {} AS document_no, e.name, lr.subject_employee_id, lr.leave_type, \
                lr.partial_day_period, lr.start_date, lr.end_date, lr.other_days_asked_at AS asked_at, \
                {OTHER_DAYS_SQL} AS other_days \
           FROM leave_requests lr \
           JOIN person_employees_current e ON e.org_id = lr.org_id AND e.id = lr.subject_employee_id \
          WHERE lr.status = 'pending' AND lr.org_id = ",
        leave_query::DOCUMENT_NO
    ));
    query.push_bind(p.org_id.as_uuid());
    query.push(" AND lr.requester_user_id = ");
    query.push_bind(p.user_id.as_uuid());
    query
        .build_query_as()
        .fetch_all(tx.as_mut())
        .await
        .map_err(db)
}

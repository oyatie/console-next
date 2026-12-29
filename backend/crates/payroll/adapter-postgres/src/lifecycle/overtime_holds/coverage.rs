// SPDX-License-Identifier: LicenseRef-Proprietary
use super::LifecycleError;
use serde_json::Value;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Held typed overtime is covered when the day's declared entry is still current and its
/// active minutes approvals reach the minutes held. Settlement credit for typed minutes
/// does not exist yet, so the approval is the evidence.
pub(super) async fn declared_covered(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    exception: Uuid,
    hold: &Value,
) -> Result<bool, LifecycleError> {
    let Some((org, month)) = sqlx::query_as::<_, (Uuid, time::Date)>(
        "SELECT org_id,date_trunc('month',($3::jsonb->>'work_date')::date)::date FROM payroll_run_exceptions
         WHERE run_id=$1 AND id=$2 AND employee_id=($3::jsonb->>'employee_id')::uuid",
    )
    .bind(run)
    .bind(exception)
    .bind(hold)
    .fetch_optional(tx.as_mut())
    .await?
    else {
        return Ok(false);
    };
    console_platform_db::period_lock::lock_attendance_month(tx, org, month).await?;
    Ok(sqlx::query_scalar(
        "WITH h AS (
           SELECT $1::uuid AS org_id,($2::jsonb->>'employee_id')::uuid AS employee_id,
             ($2::jsonb->>'work_date')::date AS work_date,($2::jsonb->>'entry_id')::uuid AS entry_id,
             ($2::jsonb->>'minutes')::int AS minutes
         ) SELECT h.entry_id=(
             SELECT a.id FROM attendance_entries a JOIN attendance_batches b ON (b.org_id,b.id)=(a.org_id,a.batch_id)
             WHERE a.org_id=h.org_id AND a.employee_id=h.employee_id AND a.work_date=h.work_date AND b.undone_at IS NULL
             ORDER BY a.created_at DESC,a.id DESC LIMIT 1)
           AND COALESCE((SELECT sum(a.minutes) FROM attendance_declared_overtime_approvals a
             WHERE a.org_id=h.org_id AND a.employee_id=h.employee_id AND a.work_date=h.work_date
               AND a.entry_id=h.entry_id AND a.cancels_id IS NULL
               AND NOT EXISTS (SELECT 1 FROM attendance_declared_overtime_approvals c
                               WHERE c.org_id=a.org_id AND c.cancels_id=a.id)),0)>=h.minutes
         FROM h",
    )
    .bind(org)
    .bind(hold)
    .fetch_one(tx.as_mut())
    .await?)
}

/// Whether base pay, itemized overtime and the meal allowance make up the source's whole gross pay.
/// Pay for typed hours has no interval, so such a source holds none.
pub(super) fn names_every_won(source: &Value) -> bool {
    let won = |key: &str| source[key].as_i64();
    won("base_pay_won").is_some_and(|base| {
        won("monthly_gross_pay_won")
            == Some(
                base + won("overtime_pay_won").unwrap_or(0)
                    + won("meal_allowance_won").unwrap_or(0),
            )
    })
}

/// Every held minute of each component needs a verified credit or a current
/// non-work disposition. Both may cover different parts of the same interval.
pub(super) async fn covered(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    exception: Uuid,
    hold: &Value,
) -> Result<bool, LifecycleError> {
    let Some((org,month)) = sqlx::query_as::<_,(Uuid,time::Date)>(
        "SELECT org_id,date_trunc('month',($3::jsonb->>'work_date')::date)::date FROM payroll_run_exceptions
         WHERE run_id=$1 AND id=$2 AND employee_id=($3::jsonb->>'employee_id')::uuid")
        .bind(run).bind(exception).bind(hold).fetch_optional(tx.as_mut()).await? else {return Ok(false);};
    console_platform_db::period_lock::lock_attendance_month(tx, org, month).await?;
    Ok(sqlx::query_scalar("WITH held AS (
          SELECT h.org_id,h.employee_id,(x->>'work_date')::date AS work_date,
            (x->>'from_minutes')::int AS start_min,(x->>'to_minutes')::int AS end_min,(x->>'entry_id')::uuid AS entry_id
          FROM payroll_run_exceptions h CROSS JOIN (SELECT $3::jsonb AS x) v
          WHERE h.run_id=$1 AND h.id=$2 AND h.employee_id=(x->>'employee_id')::uuid
        ), current_hold AS (
          SELECT h.* FROM held h WHERE h.entry_id=(
            SELECT a.id FROM attendance_entries a JOIN attendance_batches b ON (b.org_id,b.id)=(a.org_id,a.batch_id)
            WHERE a.org_id=h.org_id AND a.employee_id=h.employee_id AND a.work_date=h.work_date AND b.undone_at IS NULL
            ORDER BY a.created_at DESC,a.id DESC LIMIT 1)
        ), dispositions AS (
          SELECT int4range(a.from_minutes,a.to_minutes) AS span FROM current_hold h JOIN attendance_overtime_approvals a USING (org_id,employee_id,work_date)
          WHERE a.decision_kind='NOT_WORK' AND a.cancels_id IS NULL AND a.non_work->>'entry_id'=h.entry_id::text
            AND a.from_minutes<h.end_min AND a.to_minutes>h.start_min
            AND NOT EXISTS (SELECT 1 FROM attendance_overtime_approvals c WHERE c.org_id=h.org_id AND c.cancels_id=a.id)
          UNION ALL
          SELECT int4range(e.from_minutes,e.to_minutes) AS span FROM current_hold h JOIN attendance_exceptions e USING (org_id,employee_id,work_date)
          JOIN attendance_exception_resolutions r ON (r.org_id,r.exception_id)=(e.org_id,e.id)
          WHERE e.status='RESOLVED' AND e.kind IN ('UNAPPROVED_OVERTIME','HOLIDAY_WORK') AND r.action='NOT_WORK'
            AND e.from_minutes<h.end_min AND e.to_minutes>h.start_min
            AND length(btrim(r.reason_code))>0 AND length(btrim(r.reason))>0 AND jsonb_array_length(r.evidence)>0
            AND (r.worker_notice_via='IN_APP' OR (r.worker_notice_via='WRITTEN' AND r.worker_notified_on IS NOT NULL))
            AND h.entry_id = (
              SELECT a.id FROM attendance_entries a JOIN attendance_batches b ON (b.org_id,b.id)=(a.org_id,a.batch_id)
              WHERE a.org_id=h.org_id AND a.employee_id=h.employee_id AND a.work_date=h.work_date
                AND a.created_at<=r.resolved_at AND (b.undone_at IS NULL OR r.resolved_at<b.undone_at)
              ORDER BY a.created_at DESC,a.id DESC LIMIT 1)
        ), credited AS (
          SELECT o.pay_component,int4range(o.from_minutes,o.to_minutes) AS span FROM held h
          JOIN payroll_overtime_settlements o USING (org_id,employee_id,work_date)
          WHERE o.run_id=$1 AND o.revision=(SELECT max(s.revision) FROM payroll_wage_sources s WHERE
            (s.org_id,s.run_id,s.employee_id)=(o.org_id,o.run_id,o.employee_id))
        ), components AS (
          SELECT jsonb_array_elements_text(CASE WHEN jsonb_array_length($3::jsonb->'pay_components')>0 THEN
            $3::jsonb->'pay_components' ELSE '[\"UNCLASSIFIED\"]'::jsonb END) AS component
        ) SELECT EXISTS(SELECT 1 FROM held h WHERE NOT EXISTS (
          SELECT 1 FROM components c WHERE NOT COALESCE((
            SELECT range_agg(span) @> int4range(h.start_min,h.end_min) FROM (
              SELECT span FROM dispositions UNION ALL SELECT span FROM credited WHERE pay_component=c.component
            ) coverage),false)))")
        .bind(run).bind(exception).bind(hold).fetch_one(tx.as_mut()).await?)
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! One leave request opened as an approval document, and its two decisions: approve, or ask for
//! another time. The law gives the employer no refusal, so there is none here.
use super::decision::changed;
use super::decision_request::{Decision, DecisionRequest};
use super::leave::days;
use super::leave_query::{Filter, LeaveRow, others, rows};
use super::sources::source_catalog;
use super::*;
use console_kernel_core::{BranchScope, Date, ErrorKind, LeaveRequestId, TraceContext};
use console_leave_adapter_postgres::decisions::{DecideLeaveRequestCommand, DecisionScope};
use console_leave_adapter_postgres::{PgLeaveStore, ResolveLeaveChargeQuery};
use console_leave_domain::{
    COMMENT_MAX, LeaveChargeEvidence, LeaveDateCharge, LeaveDecision, LeaveType, NonWorkBasis,
    PartialDayPeriod, WorkObligation, validate_decision_comment,
};
use console_platform_authz::cedar_pbac::actions::approval_document_read;
use serde_json::json;
use sha2::{Digest, Sha256};

/// A request as its viewer reads it, with what a decision on it needs.
pub(super) struct Opened {
    row: LeaveRow,
    pub document: Value,
    /// Why the viewer cannot approve it now.
    refusal: Option<&'static str>,
    /// What the work schedule charges for a request filed before it could say.
    projected: Option<LeaveChargeEvidence>,
}

fn total(charges: &[LeaveDateCharge]) -> i64 {
    charges.iter().map(|day| day.units.micros()).sum()
}

fn day(date: Date, charge: Option<&LeaveDateCharge>, others_away: i64) -> Value {
    let (minutes, off) = match charge.map(|c| &c.obligation) {
        Some(WorkObligation::Scheduled { minutes }) => (Some(*minutes), None),
        Some(WorkObligation::NotScheduled { basis }) => (
            None,
            Some(match basis {
                NonWorkBasis::RestDay => "rest_day",
                NonWorkBasis::PublicHoliday => "public_holiday",
                NonWorkBasis::SubstituteHoliday => "substitute_holiday",
                NonWorkBasis::ContractualDayOff => "contractual_day_off",
                NonWorkBasis::Other => "other",
            }),
        ),
        None => (None, None),
    };
    json!({ "date": date.to_string(), "scheduled_minutes": minutes, "day_off": off,
            "charge_units": charge.map(|c| days(c.units.micros())), "others_away": others_away })
}

pub(super) async fn open(
    store: &PgLeaveStore,
    p: &Principal,
    id: Uuid,
) -> Result<Option<Opened>, KernelError> {
    let reader = p.clone();
    let found = console_platform_db::with_org_locking_snapshot::<_, _, crate::error::AppError>(
        store.pool(),
        p.org_id,
        move |tx| {
            Box::pin(async move {
                let failed = |e: String| crate::error::AppError::Internal(e);
                let scope = DecisionScope::load(tx, reader.org_id, reader.user_id)
                    .await
                    .map_err(|e| failed(e.to_string()))?;
                let filter = Filter {
                    id: Some(id),
                    limit: 1,
                    ..Filter::default()
                };
                let row = rows(tx, &reader, &scope, &filter).await?.pop();
                let org = reader.org_id.to_string();
                if !approval_document_read::decide(
                    &reader.user_id.to_string(),
                    &org,
                    &org,
                    row.is_some(),
                )
                .map_err(failed)?
                {
                    return Ok(None);
                }
                let Some(row) = row else { return Ok(None) };
                let others = others(tx, &reader, &scope, &row).await?;
                let away: Vec<(Date, i64)> = sqlx::query_as(AWAY_BY_DAY_SQL)
                    .bind(row.subject_employee_id)
                    .bind(row.start_date)
                    .bind(row.end_date)
                    .fetch_all(tx.as_mut())
                    .await?;
                let on_duty: i64 = sqlx::query_scalar(ON_DUTY_SQL)
                    .bind(row.id)
                    .fetch_one(tx.as_mut())
                    .await?;
                Ok(Some((row, others, away, on_duty)))
            })
        },
    )
    .await
    .map_err(db)?;
    let Some((row, others, away, on_duty)) = found else {
        return Ok(None);
    };
    let projected = if row.status == "pending" && row.charge_micros.is_none() && row.in_scope {
        store
            .projected_charge(ResolveLeaveChargeQuery {
                org_id: p.org_id,
                branch_id: row.branch_id,
                subject_employee_id: row.subject_employee_id,
                leave_type: LeaveType::parse(&row.leave_type)?,
                start_date: row.start_date,
                end_date: row.end_date,
                partial_day_period: row
                    .partial_day_period
                    .as_deref()
                    .map(PartialDayPeriod::parse)
                    .transpose()?,
                as_of: row.created_at,
            })
            .await
            .map_err(db)?
    } else {
        None
    };
    let (document, refusal) = document(&row, projected.as_ref(), others, &away, on_duty)?;
    Ok(Some(Opened {
        row,
        document,
        refusal,
        projected,
    }))
}

/// Teammates away per day, whoever may decide for them: a count names nobody.
const AWAY_BY_DAY_SQL: &str = "SELECT day::date, count(DISTINCT te.id) \
     FROM generate_series($2::date, $3::date, interval '1 day') day \
     JOIN person_employees_current e ON e.id = $1 \
     LEFT JOIN (leave_requests o JOIN person_employees_current te ON te.org_id = o.org_id \
                AND te.id = o.subject_employee_id AND te.employment_status = 'ACTIVE') \
       ON o.org_id = e.org_id AND te.id <> e.id AND o.status IN ('pending', 'approved') \
      AND day::date BETWEEN o.start_date AND o.end_date \
      AND (te.org_unit_id = e.org_unit_id OR (te.org_unit_id IS NULL AND e.org_unit_id IS NULL \
           AND NULLIF(btrim(te.org_unit), '') = NULLIF(btrim(e.org_unit), ''))) \
     GROUP BY day ORDER BY day";

/// Who would be left at the branch if this leave went ahead, counted as the decision counts them:
/// asking for another time is open only when nobody would be.
const ON_DUTY_SQL: &str = "SELECT (SELECT count(*) FROM employees e WHERE e.org_id = r.org_id \
        AND e.home_branch_id = r.branch_id AND e.employment_status = 'ACTIVE') \
     - (SELECT count(DISTINCT o.subject_employee_id) FROM leave_requests o WHERE o.org_id = r.org_id \
        AND o.branch_id = r.branch_id AND o.status = 'approved' \
        AND o.subject_employee_id IS DISTINCT FROM r.subject_employee_id \
        AND o.start_date <= r.end_date AND o.end_date >= r.start_date) - 1 \
     FROM leave_requests r WHERE r.id = $1";

fn document(
    row: &LeaveRow,
    projected: Option<&LeaveChargeEvidence>,
    others: Vec<Value>,
    away: &[(Date, i64)],
    on_duty: i64,
) -> Result<(Value, Option<&'static str>), KernelError> {
    let charges: Option<&[LeaveDateCharge]> = row
        .date_charges
        .as_ref()
        .map(|json| json.0.as_slice())
        .or(projected.map(|charge| charge.date_charges.as_slice()));
    let charge = row
        .charge_micros
        .or(projected.map(|c| total(&c.date_charges)));
    let decidable = row.box_name == "pending";
    let refusal = row
        .refusal(charge)
        .or((decidable && charge.is_none()).then_some("leave_calendar_review_required"));
    let time_change = decidable && row.bound;
    let days: Vec<Value> = away
        .iter()
        .map(|(date, away)| {
            day(
                *date,
                charges.and_then(|c| c.iter().find(|d| d.date == *date)),
                *away,
            )
        })
        .collect();

    let mut document = row.document(&source_catalog()?.leave.ko);
    document["decision_refusal"] = json!(refusal);
    document["leave"]["charge_units"] = json!(charge.map(super::leave::days));
    document["leave"]["remaining_after_units"] = json!(row.remaining_after(charge));
    // Who else is away changes without the request changing, so it stays out of the token.
    document["fingerprint"] = json!(hex::encode(Sha256::digest(
        json!([
            row.id,
            row.request_version,
            row.status,
            charge,
            row.remaining_micros,
            row.period_closed,
            charges.map(|c| serde_json::to_value(c).unwrap_or_default()),
        ])
        .to_string()
        .as_bytes(),
    )));
    document["leave"]["days"] = json!(days);
    document["leave"]["others"] = json!(others);
    document["body"] = json!([]);
    let acts = decidable && (refusal.is_none() || time_change);
    document["consequence"] = json!(if acts { "final" } else { "" });
    document["opinion_max"] = json!(if acts { COMMENT_MAX } else { 0 });
    document["my_actions"] = if acts {
        json!({ "kind": "approve", "step_up_required": false,
                "time_change": { "available": time_change && on_duty < 1, "on_duty": on_duty.max(0) } })
    } else {
        json!({ "kind": "none" })
    };
    Ok((document, refusal))
}

fn unavailable() -> KernelError {
    KernelError::conflict("this document is not awaiting your decision")
        .with_code("approval_decision_unavailable")
}

pub(super) async fn decide(
    store: &PgLeaveStore,
    p: &Principal,
    id: Uuid,
    body: DecisionRequest,
) -> Result<Value, KernelError> {
    let opened = open(store, p, id).await?.ok_or_else(document::missing)?;
    if opened.document["fingerprint"] != json!(body.seen_fingerprint) {
        return Err(changed());
    }
    let decision = match body.decision {
        Decision::Approve => LeaveDecision::Approve,
        Decision::TimeChange => LeaveDecision::TimeChange,
        Decision::Reject | Decision::Return => return Err(unavailable()),
    };
    let offered = opened.document["my_actions"]["kind"] == "approve";
    if !offered || (decision == LeaveDecision::Approve && opened.refusal.is_some()) {
        return Err(opened.refusal.map_or_else(unavailable, |code| {
            KernelError::conflict("this leave request cannot be approved now").with_code(code)
        }));
    }
    if decision == LeaveDecision::TimeChange && body.opinion.trim().is_empty() {
        return Err(
            KernelError::validation("opinion: the applicant is told why")
                .with_code("leave_time_change_message_required")
                .with_field("opinion"),
        );
    }
    let comment = validate_decision_comment(decision, Some(&body.opinion))
        .map_err(|error| error.with_field("opinion"))?;
    store
        .decide_as_shown(
            DecideLeaveRequestCommand {
                request_id: LeaveRequestId::from_uuid(id),
                decider: p.user_id,
                branch_scope: BranchScope::All,
                expected_version: Some(opened.row.request_version),
                decision,
                comment,
                trace: TraceContext::generate(),
                occurred_at: OffsetDateTime::now_utc(),
            },
            opened.projected,
        )
        .await
        .map_err(KernelError::from)
        .map_err(|error| match error.code {
            // Somebody else decided it between the read above and the write.
            Some("leave_concurrent_modification") => changed(),
            None if error.kind == ErrorKind::Conflict => changed(),
            _ => error,
        })?;
    let outcome = match decision {
        LeaveDecision::Approve => "APPROVED",
        LeaveDecision::TimeChange => "TIME_CHANGE",
    };
    Ok(json!({ "decision": outcome, "status": outcome }))
}

/// One request of a bulk approval: only as the list showed it, charge included.
pub(super) async fn approve_listed(
    store: &PgLeaveStore,
    p: &Principal,
    id: Uuid,
    revision: i64,
    comment: Option<String>,
) -> Result<Value, KernelError> {
    let opened = open(store, p, id).await?.ok_or_else(document::missing)?;
    if opened.row.request_version != revision {
        return Err(changed());
    }
    if opened.row.status == "pending" && opened.row.charge_micros.is_none() {
        return Err(
            KernelError::conflict("the charge is confirmed on the document itself")
                .with_code("leave_calendar_review_required"),
        );
    }
    let body = DecisionRequest {
        decision: Decision::Approve,
        seen_fingerprint: opened.document["fingerprint"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
        opinion: comment.unwrap_or_default(),
        reason_code: None,
        note: None,
        step_up: None,
        sole_holder_acknowledged: false,
        sole_holder_step_up: None,
    };
    decide(store, p, id, body).await
}

#[cfg(test)]
mod tests {
    use super::super::leave::PREFIX;
    use super::*;
    use console_leave_domain::LeaveUnits;

    #[test]
    fn a_document_id_names_a_leave_request_only_with_its_prefix() {
        let id = Uuid::from_u128(7);
        assert_eq!(super::super::leave::key(&format!("{PREFIX}{id}")), Some(id));
        assert_eq!(super::super::leave::key(&id.to_string()), None);
        assert_eq!(super::super::leave::key("payroll_run:x"), None);
    }

    #[test]
    fn a_charge_is_the_exact_sum_of_its_days() {
        let half = LeaveUnits::from_micros(500_000).expect("units");
        let charge = |units| LeaveDateCharge {
            date: Date::MIN,
            obligation: WorkObligation::Scheduled { minutes: 480 },
            units,
        };
        assert_eq!(
            total(&[charge(half), charge(LeaveUnits::ONE_DAY)]),
            1_500_000
        );
    }
}

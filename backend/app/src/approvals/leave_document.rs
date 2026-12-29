// SPDX-License-Identifier: LicenseRef-Proprietary
//! One leave request opened as an approval document: its days as they cost now, who else is away, and
//! what the viewer can do.
use super::leave::{current_charges, days};
use super::leave_other_days::ASKABLE_SQL;
use super::leave_query::{Filter, LeaveRow, others, rows};
use super::leave_sole_holder::{self, Alone};
use super::sources::source_catalog;
use super::*;
use console_kernel_core::Date;
use console_leave_adapter_postgres::decisions::{CurrentCharge, DecisionScope};
use console_leave_adapter_postgres::{PgLeaveStore, ResolveLeaveChargeQuery};
use console_leave_domain::{
    COMMENT_MAX, LeaveDateCharge, LeaveType, NonWorkBasis, PartialDayPeriod, WorkObligation,
};
use console_platform_authz::cedar_pbac::actions::approval_document_read;
use serde_json::json;
use sha2::{Digest, Sha256};

/// A request as its viewer reads it, with what a decision on it needs.
pub(super) struct Opened {
    pub row: LeaveRow,
    pub document: Value,
    /// Why the viewer cannot approve it now.
    pub refusal: Option<&'static str>,
    /// What the days cost now, where the request carries another charge or nobody can say.
    pub recharge: Option<CurrentCharge>,
}

fn day(date: Date, charge: Option<&LeaveDateCharge>, others_away: Option<i64>) -> Value {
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
                let mut duty = sqlx::QueryBuilder::new(format!(
                    "{DUTY_SQL}, {ASKABLE_SQL} AS askable FROM leave_requests r WHERE r.id = "
                ));
                duty.push_bind(row.id);
                let duty: Duty = duty.build_query_as().fetch_one(tx.as_mut()).await?;
                let alone = leave_sole_holder::alone_in_tx(tx, &reader, &row)
                    .await
                    .map_err(|e| failed(e.to_string()))?;
                let now = current_charges(tx, &reader, std::slice::from_ref(&row))
                    .await
                    .map_err(|e| failed(e.to_string()))?
                    .pop()
                    .flatten();
                Ok(Some((row, now, others, away, duty, alone)))
            })
        },
    )
    .await
    .map_err(db)?;
    let Some((row, now, others, away, duty, alone)) = found else {
        return Ok(None);
    };
    let (document, refusal) = document(
        &row,
        now.as_ref(),
        (others, &away),
        &duty,
        (p, alone.as_ref()),
    )?;
    let recorded = row.date_charges.as_ref().map(|days| &days.0);
    let recharge = now.filter(|now| match now {
        CurrentCharge::Days(now) => recorded != Some(&now.date_charges),
        CurrentCharge::NoWorkday | CurrentCharge::Unknown => true,
    });
    Ok(Some(Opened {
        row,
        document,
        refusal,
        recharge,
    }))
}

pub(super) fn charge_query(
    p: &Principal,
    row: &LeaveRow,
) -> Result<ResolveLeaveChargeQuery, KernelError> {
    Ok(ResolveLeaveChargeQuery {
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

/// Who works at the branch, and who of the others is on leave on any of the days, counted as the
/// decision counts them.
#[derive(sqlx::FromRow)]
struct Duty {
    active: i64,
    away: i64,
    /// Whether the applicant can still be asked for another day.
    askable: bool,
}

impl Duty {
    /// Who would be left if this leave went ahead.
    const fn left(&self) -> i64 {
        self.active - self.away - 1
    }

    /// Asking for another time is open only when nobody would be left where somebody works.
    const fn short(&self) -> bool {
        self.active > 0 && self.left() < 1
    }
}

const DUTY_SQL: &str = "SELECT (SELECT count(*) FROM employees e WHERE e.org_id = r.org_id \
        AND e.home_branch_id = r.branch_id AND e.employment_status = 'ACTIVE') AS active, \
     (SELECT count(DISTINCT o.subject_employee_id) FROM leave_requests o WHERE o.org_id = r.org_id \
        AND o.branch_id = r.branch_id AND o.status = 'approved' \
        AND o.subject_employee_id IS DISTINCT FROM r.subject_employee_id \
        AND o.start_date <= r.end_date AND o.end_date >= r.start_date) AS away";

fn document(
    row: &LeaveRow,
    now: Option<&CurrentCharge>,
    (others, away): (Vec<Value>, &[(Date, i64)]),
    duty: &Duty,
    (p, alone): (&Principal, Option<&Alone>),
) -> Result<(Value, Option<&'static str>), KernelError> {
    let charge = row.charge(now);
    let charges = match now {
        None => row.date_charges.as_ref().map(|json| json.0.as_slice()),
        Some(CurrentCharge::Days(now)) => Some(now.date_charges.as_slice()),
        Some(_) => None,
    };
    let consent = match alone {
        Some(Alone::Consent(terms)) => Some(terms),
        _ => None,
    };
    let mine = row.box_name == "pending";
    let refusal = row.refusal(charge, consent.is_some());
    let bound = mine && row.bound;
    let days: Vec<Value> = away
        .iter()
        .map(|(date, away)| {
            day(
                *date,
                charges.and_then(|c| c.iter().find(|d| d.date == *date)),
                row.current().then_some(*away),
            )
        })
        .collect();

    let mut document = row.document(&source_catalog()?.leave.ko, charge);
    document["decision_refusal"] = json!(refusal);
    // Who else is away changes without the request changing, so it stays out of the token.
    let fingerprint = hex::encode(Sha256::digest(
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
    ));
    document["fingerprint"] = json!(fingerprint);
    document["leave"]["days"] = json!(days);
    document["leave"]["others"] = json!(others);
    document["body"] = json!([]);
    let offer = consent.filter(|_| refusal.is_none());
    let acts = (mine && (refusal.is_none() || bound)) || offer.is_some();
    document["consequence"] = json!(if acts { "final" } else { "" });
    document["opinion_max"] = json!(if acts { COMMENT_MAX } else { 0 });
    document["my_actions"] = if let Some(terms) = offer {
        super::payroll_run_offer::sole_holder_offer(&leave_sole_holder::consent(
            terms,
            p,
            row,
            &fingerprint,
        ))
    } else if acts {
        let mut actions = json!({ "kind": "approve", "step_up_required": false,
            "time_change": { "available": bound && duty.short(), "on_duty": duty.left().max(0) },
            "ask_other_days": bound && duty.askable });
        // Leave a person has is not rejected: only days they do not have, or that cost nothing any more.
        // What nobody can approve as it stands can always go back.
        let reject = charge == Some(0) || row.over_balance(charge);
        let returned = row.period_closed || charge.is_none() || row.remaining_micros.is_none();
        if bound && (reject || returned) {
            actions["send_back"] = json!({ "reject": reject });
        }
        actions
    } else if let Some(Alone::AskToLink(actions)) = alone {
        actions.clone()
    } else {
        json!({ "kind": "none" })
    };
    Ok((document, refusal))
}

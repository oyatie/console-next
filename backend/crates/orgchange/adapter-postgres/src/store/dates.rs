// SPDX-License-Identifier: LicenseRef-Proprietary
//! The day a change takes effect: never before the day it was decided, and never a day its check
//! would refuse.
use crate::*;

/// Moves a date that has passed to today and keeps both in the history; any other date stays.
pub(super) async fn date_today_if_past(
    tx: Tx<'_, '_>,
    (org, actor, now): (OrgId, UserId, OffsetDateTime),
    id: Uuid,
    was: Date,
) -> Result<Date, PgOrgChangeError> {
    let today = today_kst();
    if was >= today {
        return Ok(was);
    }
    sqlx::query(
        "UPDATE org_change_requests SET effective_date = $2, updated_at = $3 WHERE id = $1",
    )
    .bind(id)
    .bind(today)
    .bind(now)
    .execute(tx.as_mut())
    .await?;
    let dates = format!("{was}/{today}");
    insert_event(
        tx,
        org,
        id,
        actor,
        "date.passed",
        None,
        None,
        Some(&dates),
        now,
    )
    .await?;
    Ok(today)
}

/// The day an approved change takes effect on, and what the check finds on it, which whoever
/// approved it is told: a refusal then is met by nobody but the schedule.
pub(super) async fn check_approved(
    tx: Tx<'_, '_>,
    run: (OrgId, UserId, OffsetDateTime),
    id: Uuid,
    request: &RequestRow,
    ports: RehearsalPorts<'_>,
) -> Result<Option<PreflightReport>, PgOrgChangeError> {
    let approved = RequestRow {
        effective_date: date_today_if_past(tx, run, id, request.effective_date).await?,
        ..request.clone()
    };
    match check(tx, run, id, &approved, ports).await {
        // The check informs whoever approves and stops nothing, so one that cannot run does not either.
        Err(PgOrgChangeError::Domain(error)) => {
            tracing::warn!(request = %id, error = %error, "approved org change left unchecked");
            let mut submitted = require_detail(tx, id).await?.preflight;
            if let Some(report) = &mut submitted
                && report.warnings.iter().all(|w| w.code != CHECKED_IN_PART)
            {
                report.warnings.push(checked_in_part());
            }
            Ok(submitted)
        }
        report => report.map(Some),
    }
}

/// What the check finds with the scheduled `request` on its new date. What only that date brings
/// stops the move; what stops the change on either date does not, for a later date is often what
/// gives the time to resolve it.
pub(super) async fn check_new_date(
    tx: Tx<'_, '_>,
    run: (OrgId, UserId, OffsetDateTime),
    id: Uuid,
    request: &RequestRow,
    to: Date,
    ports: RehearsalPorts<'_>,
) -> Result<PreflightReport, PgOrgChangeError> {
    let before = check(tx, run, id, request, ports).await?;
    let moved = RequestRow {
        effective_date: to,
        ..request.clone()
    };
    let report = check(tx, run, id, &moved, ports).await?;
    let stops = |b: &&PreflightBlocker| before.blockers.iter().all(|was| was.code != b.code);
    let new: Vec<_> = report.blockers.iter().filter(stops).collect();
    if new.is_empty() {
        return Ok(report);
    }
    let codes = new.into_iter().map(|b| b.code.clone()).collect();
    Err(PgOrgChangeError::PreflightBlocked(codes))
}

async fn check(
    tx: Tx<'_, '_>,
    run: (OrgId, UserId, OffsetDateTime),
    id: Uuid,
    request: &RequestRow,
    ports: RehearsalPorts<'_>,
) -> Result<PreflightReport, PgOrgChangeError> {
    let mut report = compute_preflight(
        tx,
        run.0,
        request.kind,
        &request.target,
        &request.proposal,
        request.effective_date,
        run.2,
        None,
    )
    .await?;
    dry_run_apply(tx, run, id, request, ports, (false, None), &mut report).await?;
    Ok(report)
}

// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::*;
use std::sync::Mutex;

const MAX_DUE_PER_ORG_TICK: usize = 200;

/// Bounded exponential backoff for refused scheduled org changes:
/// 5m, 10m, 20m, 40m, 80m, 160m, capped at 6 hours (360m).
pub(crate) fn schedule_backoff(attempt_count: i32) -> time::Duration {
    let shift = attempt_count.saturating_sub(1).clamp(0, 7).cast_unsigned();
    let minutes = (5_i64 << shift).min(360);
    time::Duration::minutes(minutes)
}

enum ClaimOutcome {
    Empty,
    Applied,
    Deferred,
}

/// A scheduled change (APPROVED, its effective date not come) is its drafter's to
/// move or cancel under `approval.policy.org_structure = none`; once a routed
/// change is approved, only someone who may apply it changes it
/// (403 `org_change_scheduled_locked`).
pub(crate) async fn may_touch_scheduled(
    tx: Tx<'_, '_>,
    org: OrgId,
    request: &RequestRow,
    holds_apply: bool,
) -> Result<(), PgOrgChangeError> {
    if request.status == OrgChangeStatus::Approved
        && !holds_apply
        && approval_routes_in_tx(tx.as_mut(), org, SettingKey::ApprovalPolicyOrgStructure).await?
    {
        return Err(KernelError::forbidden(
            "an approved change is moved or cancelled by someone who may apply it",
        )
        .with_code(ORG_CHANGE_SCHEDULED_LOCKED)
        .into());
    }
    Ok(())
}

/// Scheduled-change edit: a scheduled change keeps its content and moves its
/// effective date and/or reason. Moved to today, it applies at once, as a
/// change dated today does on submit. Rescheduling clears any scheduler backoff.
pub(crate) async fn reschedule_in_tx(
    tx: Tx<'_, '_>,
    (org, actor, now): (OrgId, UserId, OffsetDateTime),
    id: Uuid,
    patch: &DraftPatch,
    ports: (
        Option<&dyn EmploymentTransferPort>,
        Option<&dyn OrgUnitWritePort>,
    ),
) -> Result<Vec<AuditEvent>, PgOrgChangeError> {
    if patch.kind.is_some() || patch.proposal.is_some() {
        return Err(KernelError::conflict(
            "a scheduled change keeps its content; cancel it and draft a new one",
        )
        .with_code(ORG_CHANGE_SCHEDULED_CONTENT)
        .into());
    }
    sqlx::query(
        "UPDATE org_change_requests SET effective_date = COALESCE($2, effective_date), \
         reason = COALESCE($3, reason), schedule_attempt_count = 0, \
         schedule_next_attempt_at = NULL, updated_at = $4 WHERE id = $1",
    )
    .bind(id)
    .bind(patch.effective_date)
    .bind(patch.reason.as_deref())
    .bind(now)
    .execute(tx.as_mut())
    .await?;
    let moved = lock_request(tx, id).await?;
    insert_event(
        tx,
        org,
        id,
        actor,
        "reschedule",
        Some(OrgChangeStatus::Approved),
        Some(OrgChangeStatus::Approved),
        Some(&format!("effectiveDate={}", moved.effective_date)),
        now,
    )
    .await?;
    let mut audits = vec![audit(
        org,
        actor,
        "org_change.draft.update",
        "org_change_request",
        id.to_string(),
        now,
    )?];
    let today = today_kst();
    if today >= moved.effective_date {
        let (people, units) = ports;
        audits.extend(
            effectuate_in_tx(tx, (org, actor, now, today), id, &moved, people, units).await?,
        );
    }
    Ok(audits)
}

impl PgOrgChangeStore {
    /// Applies every due APPROVED change across tenants, each claimed in its own
    /// audited transaction via `FOR UPDATE SKIP LOCKED`. Refused changes stay
    /// APPROVED with their refusal recorded once per reason and back off
    /// exponentially so they cannot starve healthy due changes.
    pub async fn effectuate_due(&self, through: Date) -> Result<usize, String> {
        self.effectuate_due_at(through, OffsetDateTime::now_utc())
            .await
    }

    /// The worker's UTC clock is explicit so the configured boundary and backoff are reproducible.
    pub async fn effectuate_due_at(
        &self,
        today: Date,
        now: OffsetDateTime,
    ) -> Result<usize, String> {
        let orgs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM platform_list_organizations()")
            // rls-arming: ok platform_list_organizations() is the SECURITY DEFINER id-only tenant discovery; every per-org statement below runs under with_org_conn / with_audits
            .fetch_all(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
        let mut applied = 0;
        for org_uuid in orgs {
            let org = OrgId::from_uuid(org_uuid);
            let through = with_org_conn(&self.pool, org, move |tx| {
                Box::pin(async move {
                    let at = apply_time_in_tx(tx, org, now).await?;
                    let through = due_through(today, now, at);
                    tracing::info!(
                        org = %org,
                        key = SettingKey::OrgChangeApplyTime.as_str(),
                        value = %at,
                        %through,
                        "scheduled org change apply time resolved"
                    );
                    Ok::<_, PgOrgChangeError>(through)
                })
            })
            .await;
            let through = match through {
                Ok(through) => through,
                Err(error) => {
                    tracing::warn!(
                        org = %org,
                        error = %error.message(),
                        "due org change boundary could not be resolved; retrying next run"
                    );
                    continue;
                }
            };
            for _ in 0..MAX_DUE_PER_ORG_TICK {
                match self.effectuate_next_due(org, through, now).await {
                    Ok(ClaimOutcome::Applied) => applied += 1,
                    Ok(ClaimOutcome::Deferred) => {}
                    Ok(ClaimOutcome::Empty) => break,
                    Err(error) => {
                        tracing::warn!(
                            org = %org,
                            error = %error.message(),
                            "scheduled org change tick stopped early for org"
                        );
                        break;
                    }
                }
            }
        }
        Ok(applied)
    }

    /// Claims one unlocked due APPROVED request (`FOR UPDATE SKIP LOCKED`) and
    /// applies it inside the same audited transaction.
    async fn effectuate_next_due(
        &self,
        org: OrgId,
        through: Date,
        now: OffsetDateTime,
    ) -> Result<ClaimOutcome, PgOrgChangeError> {
        let (people, units) = (self.employment_transfer(), self.org_unit_write.clone());
        let claimed = Arc::new(Mutex::new(None::<Uuid>));
        let claimed_in_tx = Arc::clone(&claimed);
        let outcome = with_audits(&self.pool, org, move |tx| {
            Box::pin(async move {
                let row = sqlx::query(
                    "SELECT id, code, kind, status, target_kind, target_ref, target_label, \
                            effective_date, reason, proposal, preflight, headcount, site_count, \
                            team_count, supersedes_id, drafted_by, created_at, updated_at \
                     FROM org_change_requests \
                     WHERE status = 'APPROVED' \
                       AND effective_date <= $1 \
                       AND (schedule_next_attempt_at IS NULL OR schedule_next_attempt_at <= $2) \
                     ORDER BY COALESCE(schedule_next_attempt_at, to_timestamp(0)) ASC, \
                              effective_date ASC, created_at ASC, id ASC \
                     LIMIT 1 \
                     FOR UPDATE SKIP LOCKED",
                )
                .bind(through)
                .bind(now)
                .fetch_optional(tx.as_mut())
                .await?;
                let Some(row) = row else {
                    return Ok::<_, PgOrgChangeError>((ClaimOutcome::Empty, vec![]));
                };
                let id: Uuid = row.try_get("id")?;
                if let Ok(mut slot) = claimed_in_tx.lock() {
                    *slot = Some(id);
                }
                let request = request_row(&row)?;
                let actor = UserId::from_uuid(request.drafted_by);
                let audits = effectuate_in_tx(
                    tx,
                    (org, actor, now, through),
                    id,
                    &request,
                    people.as_deref(),
                    units.as_deref(),
                )
                .await?;
                let audits = audits
                    .into_iter()
                    .map(|event| event.with_source(console_kernel_core::AuditSource::Scheduler))
                    .collect();
                Ok((ClaimOutcome::Applied, audits))
            })
        })
        .await;
        match outcome {
            Ok(status) => Ok(status),
            Err(error) => {
                let claimed_id = claimed.lock().ok().and_then(|slot| *slot);
                let Some(id) = claimed_id else {
                    return Err(error);
                };
                tracing::warn!(
                    org = %org,
                    change = %id,
                    error = %error.message(),
                    "scheduled org change did not apply; scheduling retry backoff"
                );
                self.record_attempt_failure(org, id, &error, now).await?;
                Ok(ClaimOutcome::Deferred)
            }
        }
    }

    /// Records the refusal reason (once per distinct non-internal reason) and
    /// advances exponential backoff so stuck requests yield queue slots.
    async fn record_attempt_failure(
        &self,
        org: OrgId,
        id: Uuid,
        error: &PgOrgChangeError,
        now: OffsetDateTime,
    ) -> Result<(), PgOrgChangeError> {
        let record_event = error.kind() != ErrorKind::Internal;
        let detail: String = error.message().chars().take(500).collect();
        with_org_conn(&self.pool, org, move |tx| {
            Box::pin(async move {
                let row = sqlx::query(
                    "SELECT drafted_by, status, schedule_attempt_count \
                     FROM org_change_requests \
                     WHERE id = $1 \
                     FOR UPDATE SKIP LOCKED",
                )
                .bind(id)
                .fetch_optional(tx.as_mut())
                .await?;
                let Some(row) = row else {
                    return Ok(());
                };
                let status =
                    OrgChangeStatus::from_db(row.try_get::<String, _>("status")?.as_str())?;
                if status != OrgChangeStatus::Approved {
                    return Ok(());
                }
                let attempts: i32 = row.try_get("schedule_attempt_count")?;
                let next_attempts = attempts.saturating_add(1);
                let next_attempt_at = now + schedule_backoff(next_attempts);
                sqlx::query(
                    "UPDATE org_change_requests \
                     SET schedule_attempt_count = $2, schedule_next_attempt_at = $3 \
                     WHERE id = $1",
                )
                .bind(id)
                .bind(next_attempts)
                .bind(next_attempt_at)
                .execute(tx.as_mut())
                .await?;
                if record_event {
                    let seen: bool = sqlx::query_scalar(
                        "SELECT EXISTS (SELECT 1 FROM org_change_events WHERE request_id = $1 \
                         AND action = 'effectuate.refused' AND reason = $2)",
                    )
                    .bind(id)
                    .bind(&detail)
                    .fetch_one(tx.as_mut())
                    .await?;
                    if !seen {
                        let drafted_by: Uuid = row.try_get("drafted_by")?;
                        insert_event(
                            tx,
                            org,
                            id,
                            UserId::from_uuid(drafted_by),
                            "effectuate.refused",
                            None,
                            None,
                            Some(&detail),
                            now,
                        )
                        .await?;
                    }
                }
                Ok(())
            })
        })
        .await
    }
}

#[cfg(test)]
mod backoff_tests {
    use super::schedule_backoff;
    use time::Duration;

    #[test]
    fn backoff_scales_exponentially_and_caps_at_six_hours() {
        assert_eq!(schedule_backoff(1), Duration::minutes(5));
        assert_eq!(schedule_backoff(2), Duration::minutes(10));
        assert_eq!(schedule_backoff(3), Duration::minutes(20));
        assert_eq!(schedule_backoff(4), Duration::minutes(40));
        assert_eq!(schedule_backoff(5), Duration::minutes(80));
        assert_eq!(schedule_backoff(6), Duration::minutes(160));
        assert_eq!(schedule_backoff(7), Duration::minutes(320));
        assert_eq!(schedule_backoff(8), Duration::minutes(360));
        assert_eq!(schedule_backoff(100), Duration::minutes(360));
    }
}

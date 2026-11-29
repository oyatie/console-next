// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_inspection_application::{ChangeInspectionSchedule, ScheduleChange};
use console_kernel_core::TraceContext;

impl PgInspectionStore {
    pub async fn change_schedule(
        &self,
        command: ChangeInspectionSchedule,
    ) -> Result<InspectionScheduleSummary, PgInspectionError> {
        let org = current_org().map_err(KernelError::from)?;
        let reason = command.reason.trim();
        if reason.is_empty() || reason.chars().count() > 1000 {
            return Err(KernelError::validation(
                "inspection change reason must be 1 to 1000 characters",
            )
            .into());
        }
        let reason = reason.to_owned();
        with_audits::<_, _, PgInspectionError>(&self.pool, org, |tx| Box::pin(async move {
            let schedule = lock_schedule_tx(tx, command.schedule_id).await?;
            let before = fetch_schedule_summary_tx(tx, schedule.id).await?;
            if schedule.status != InspectionScheduleStatus::Scheduled || before.updated_at != command.expected_updated_at {
                return Err(KernelError::conflict("inspection schedule has changed; refresh before editing").into());
            }
            let id = *schedule.id.as_uuid();
            let action = match command.change {
                ScheduleChange::Revise(revision) => {
                    validate_interval_days(revision.interval_days)?;
                    ensure_prevention_mechanic_tx(tx, revision.mechanic_id, schedule.branch_id).await?;
                    let note = revision.note.as_deref().map(str::trim).filter(|value| !value.is_empty());
                    sqlx::query("UPDATE regular_inspection_schedules SET mechanic_id=$2, cycle=$3,
                            interval_days=$4, due_date=$5, note=$6, last_change_reason=$7,
                            updated_at=GREATEST(clock_timestamp(), updated_at + interval '1 microsecond') WHERE id=$1")
                        .bind(id).bind(*revision.mechanic_id.as_uuid()).bind(revision.cycle.as_db_str())
                        .bind(revision.interval_days).bind(revision.due_date).bind(note).bind(&reason)
                        .execute(tx.as_mut()).await?;
                    "inspection.schedule.revise"
                }
                ScheduleChange::Cancel => {
                    sqlx::query("UPDATE regular_inspection_schedules SET status='CANCELLED', last_change_reason=$2,
                            updated_at=GREATEST(clock_timestamp(), updated_at + interval '1 microsecond') WHERE id=$1")
                        .bind(id).bind(&reason).execute(tx.as_mut()).await?;
                    "inspection.schedule.cancel"
                }
            };
            let after = fetch_schedule_summary_tx(tx, schedule.id).await?;
            let event = inspection_audit_event(action, command.actor, schedule.branch_id, "regular_inspection_schedule",
                schedule.id, TraceContext::generate(), after.updated_at)?
                .with_org(org).with_snapshots(Some(snapshot(&before)), Some(snapshot(&after)));
            Ok((after, vec![event]))
        })).await
    }
}

fn snapshot(row: &InspectionScheduleSummary) -> serde_json::Value {
    serde_json::json!({
        "mechanic_id": row.mechanic_id.to_string(), "cycle": row.cycle.as_db_str(),
        "interval_days": row.interval_days, "due_date": row.due_date.to_string(),
        "status": row.status.as_db_str(), "note": row.note, "reason": row.last_change_reason,
    })
}

// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_inspection_application::{ChangeInspectionSchedule, RevisedSchedule, ScheduleChange};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn stale_manager_cannot_overwrite_or_complete_cancelled_assignment(pool: PgPool) {
    console_platform_request_context::scope_org(OrgId::one(), async {
        let branch = seed_branch(&pool, "Service", "North").await;
        let admin = seed_user(&pool, "Scheduler", "ADMIN", None, branch).await;
        let mechanic = seed_user(&pool, "Mechanic", "MECHANIC", Some(console_identity_domain::Team::Prevention.as_db_str()), branch).await;
        let substitute = seed_user(&pool, "Relief mechanic", "MECHANIC", Some(console_identity_domain::Team::Prevention.as_db_str()), branch).await;
        let equipment = seed_equipment(&pool, branch, "999", "Depot", "INSPR-0999").await;
        let store = PgInspectionStore::new(pool.clone());
        let row = store.create_schedule(CreateInspectionScheduleCommand {
            actor: admin, branch_id: branch, equipment_id: equipment, mechanic_id: mechanic,
            cycle: InspectionCycle::Daily, interval_days: 1, due_date: NOW.date(), note: None,
            trace: TraceContext::generate(), occurred_at: NOW,
        }).await.unwrap();
        let change = |expected_updated_at, change, reason: &str| ChangeInspectionSchedule {
            schedule_id: row.id, actor: admin, expected_updated_at, change, reason: reason.to_string(),
        };
        let revision = |mechanic_id| ScheduleChange::Revise(RevisedSchedule {
            mechanic_id, cycle: InspectionCycle::Weekly, due_date: NOW.date(),
            interval_days: 7, note: Some("weekly".into()),
        });
        assert!(store.change_schedule(change(row.updated_at, revision(admin), "shift")).await.is_err());
        assert!(store.change_schedule(change(row.updated_at, ScheduleChange::Cancel, " ")).await.is_err());
        let revised = store.change_schedule(change(row.updated_at, revision(substitute), "change of shift")).await.unwrap();
        assert_eq!(revised.mechanic_id, substitute);
        assert_eq!(revised.last_change_reason.as_deref(), Some("change of shift"));
        assert!(revised.updated_at > row.updated_at);
        assert_eq!(store.change_schedule(change(row.updated_at, ScheduleChange::Cancel, "duplicate")).await.unwrap_err().kind(), console_kernel_core::ErrorKind::Conflict);
        let cancelled = store.change_schedule(change(revised.updated_at, ScheduleChange::Cancel, "asset retired")).await.unwrap();
        assert!(store.change_schedule(change(cancelled.updated_at, revision(mechanic), "revive")).await.is_err());
        assert!(store.complete_round(CompleteInspectionRoundCommand { actor: substitute, schedule_id: row.id,
            outcome: InspectionRoundOutcome::Completed, completed_at: NOW, findings: "complete".into(), note: None,
            trace: TraceContext::generate(), occurred_at: NOW }).await.is_err());
        let own = |mechanic_id, include_cancelled| ListMyInspectionSchedulesQuery {
            mechanic_id, include_cancelled, branch_scope: BranchScope::single(branch),
            due_start: NOW.date(), due_end: NOW.date()+Duration::days(1), limit: 25, offset: 0,
        };
        assert_eq!(store.list_my_due_schedules(own(mechanic,true)).await.unwrap().total, 0);
        assert_eq!(store.list_my_due_schedules(own(substitute,false)).await.unwrap().total, 0);
        let history = store.list_my_due_schedules(own(substitute,true)).await.unwrap();
        assert_eq!(history.total, 1);
        assert_eq!(history.items[0].last_change_reason.as_deref(), Some("asset retired"));
        let replacement = store.create_schedule(CreateInspectionScheduleCommand {
            actor: admin, branch_id: branch, equipment_id: equipment, mechanic_id: substitute,
            cycle: InspectionCycle::Weekly, interval_days: 7, due_date: NOW.date(), note: None,
            trace: TraceContext::generate(), occurred_at: NOW,
        }).await.unwrap();
        assert_ne!(replacement.id, row.id);
        let audit: Vec<(String, String)> = sqlx::query_as("SELECT action, after_snap->>'reason' FROM audit_events WHERE target_id=$1 AND action IN ('inspection.schedule.revise','inspection.schedule.cancel') ORDER BY occurred_at")
            .bind(row.id.to_string()).fetch_all(&pool).await.unwrap();
        assert_eq!(audit, vec![("inspection.schedule.revise".into(), "change of shift".into()), ("inspection.schedule.cancel".into(), "asset retired".into())]);
    }).await;
}

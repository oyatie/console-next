// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
//! Organization closes cover each workplace without creating another snapshot.
use console_attendance_adapter_postgres::{AttendanceStoreError, PgAttendanceStore};
use console_attendance_application::{CallerScope, CloseMonth};
use console_kernel_core::{BranchId, OrgId, UserId};
use console_platform_request_context::scope_org;
use console_platform_test_support::{runtime_role_pool, seed_branch, seed_user};
use sqlx::PgPool;
use uuid::Uuid;

async fn seed_employee(pool: &PgPool, branch: BranchId, actor: UserId, name: &str) -> Uuid {
    let employee = Uuid::new_v4();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL ROLE console_leave_cmd")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "SELECT * FROM leave_api.create_employee($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,0::numeric,$12,$13,$14,$15,$16)",
    )
    .bind(*OrgId::one().as_uuid())
    .bind(employee)
    .bind(format!("ATT-CLOSE-{employee}"))
    .bind(name)
    .bind("attendance-close")
    .bind("REGULAR")
    .bind("+821012345678")
    .bind("Operations")
    .bind("Operator")
    .bind("Seoul depot")
    .bind(*branch.as_uuid())
    .bind(format!("attendance-close-{employee}"))
    .bind("a".repeat(64))
    .bind(*actor.as_uuid())
    .bind("0123456789abcdef0123456789abcdef")
    .bind("0123456789abcdef")
    .fetch_one(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    employee
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn organization_close_prevents_a_second_close_for_any_workplace(pool: PgPool) {
    scope_org(OrgId::one(), async {
        let branch = seed_branch(&pool, "close-scope", "operations").await;
        let actor = seed_user(&pool, "Attendance Closer", "SUPER_ADMIN", branch).await;
        let caller = CallerScope {
            org_id: *OrgId::one().as_uuid(),
            user_id: *actor.as_uuid(),
            org_wide: true,
            branch_ids: Vec::new(),
        };
        let store = PgAttendanceStore::new(runtime_role_pool(&pool).await);
        let command = CloseMonth {
            month: "2026-07".into(),
            branch_scope: None,
            attest: true,
        };
        let receipt = store.close_month(&caller, command.clone()).await.unwrap();
        let workplace = CloseMonth {
            branch_scope: Some(*branch.as_uuid()),
            ..command
        };
        let preflight = store.close_checks(&caller, &workplace).await.unwrap();
        assert!(!preflight.can_close);
        assert!(
            !preflight
                .checks
                .iter()
                .find(|c| c.key == "not_already_closed")
                .unwrap()
                .ok
        );
        assert!(matches!(
            store.close_month(&caller, workplace).await,
            Err(AttendanceStoreError::CloseBlocked(_))
        ));
        let rows = store
            .list_closes(&caller, Some(*branch.as_uuid()), receipt.month)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, receipt.id);
        assert_eq!(rows[0].branch_id, None);
        let local = CallerScope {
            org_wide: false,
            branch_ids: vec![*branch.as_uuid()],
            ..caller.clone()
        };
        assert!(
            store
                .list_closes(&local, Some(*branch.as_uuid()), receipt.month)
                .await
                .unwrap()
                .is_empty(),
            "the organization receipt carries other workplaces' counts and actors"
        );
        assert!(
            !store
                .close_checks(
                    &local,
                    &CloseMonth {
                        month: "2026-07".into(),
                        branch_scope: Some(*branch.as_uuid()),
                        attest: false,
                    }
                )
                .await
                .unwrap()
                .can_close
        );
        let count: i64 =
            sqlx::query_scalar("SELECT count(*) FROM attendance_month_closes WHERE org_id=$1")
                .bind(caller.org_id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(count, 1);
    })
    .await;
}

async fn seed_entry(
    pool: &PgPool,
    org: Uuid,
    employee: Uuid,
    preparer: UserId,
    work_date: &str,
    key: &str,
) {
    let batch_id: Uuid = sqlx::query_scalar(
        "INSERT INTO attendance_batches \
         (org_id,source,evidence_kind,cells,created_by,idempotency_key,request_fingerprint) \
         VALUES ($1,'MANUAL','PAPER_SHEET',1,$2,$3,repeat('a',64)) RETURNING id",
    )
    .bind(org)
    .bind(preparer.as_uuid())
    .bind(key)
    .fetch_one(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO attendance_entries (org_id,batch_id,employee_id,work_date,kind,segments,created_by) \
         VALUES ($1,$2,$3,$4::date,'ABSENT','[]'::jsonb,$5)",
    )
    .bind(org).bind(batch_id).bind(employee).bind(work_date).bind(preparer.as_uuid())
    .execute(pool).await.unwrap();
}

#[path = "close_scope/self_approval.rs"]
mod self_approval;

/// A pay group's own payroll lock, as its payroll close makes one over months only workplaces
/// closed, is no attendance close: the company still closes the month. A tenant-wide payroll
/// freeze that straddles the month still stands in its way.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_pay_groups_payroll_lock_does_not_stop_the_company_close(pool: PgPool) {
    scope_org(OrgId::one(), async {
        let branch = seed_branch(&pool, "close-scope", "operations").await;
        let actor = seed_user(&pool, "Attendance Closer", "SUPER_ADMIN", branch).await;
        let caller = CallerScope {
            org_id: *OrgId::one().as_uuid(),
            user_id: *actor.as_uuid(),
            org_wide: true,
            branch_ids: Vec::new(),
        };
        let store = PgAttendanceStore::new(runtime_role_pool(&pool).await);
        let command = CloseMonth {
            month: "2026-07".into(),
            branch_scope: None,
            attest: true,
        };
        let entity: uuid::Uuid = sqlx::query_scalar("INSERT INTO legal_entities(org_id,id,needs_confirmation,created_change_mode)
            VALUES ($1,gen_random_uuid(),true,'MIGRATION') RETURNING id").bind(caller.org_id).fetch_one(&pool).await.unwrap();
        // June closed by its workplace, then locked for the pay group by its payroll close.
        let workplace = CloseMonth { month: "2026-06".into(), branch_scope: Some(*branch.as_uuid()), ..command.clone() };
        store.close_month(&caller, workplace).await.unwrap();
        let group: uuid::Uuid = sqlx::query_scalar(r#"INSERT INTO pay_groups(org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed)
             VALUES ($1,gen_random_uuid(),$2,'Monthly','{"day":"LAST_DAY","month_offset":0,"non_business_day":"PREVIOUS"}',
             '{"start_day":"FIRST","month_offset":0}','{"start_day":"FIRST","month_offset":0}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY']) RETURNING id"#)
            .bind(caller.org_id).bind(entity).fetch_one(&pool).await.unwrap();
        sqlx::query("INSERT INTO period_locks(org_id,domain,pay_group_id,period_start,period_end,reason)
             VALUES ($1,'payroll',$2,'2026-06-01','2026-06-30','Group freeze')")
            .bind(caller.org_id).bind(group).execute(&pool).await.unwrap();
        let company = CloseMonth { month: "2026-06".into(), ..command.clone() };
        store.close_month(&caller, company).await.unwrap();
        // The workplace's snapshot and the company's both stay current; payroll reads the newer.
        let current: i64 = sqlx::query_scalar("SELECT count(*) FROM attendance_close_snapshots WHERE month = '2026-06-01' AND superseded_at IS NULL")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(current, 2);
        sqlx::query("INSERT INTO period_locks(org_id,domain,period_start,period_end,reason)
             VALUES ($1,'payroll','2026-07-10','2026-08-10','Payroll freeze')")
            .bind(caller.org_id).execute(&pool).await.unwrap();
        assert!(matches!(store.close_month(&caller, command).await, Err(AttendanceStoreError::Conflict)));
    })
    .await;
}

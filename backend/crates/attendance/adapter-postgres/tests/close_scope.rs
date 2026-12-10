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
        let entity: uuid::Uuid = sqlx::query_scalar("INSERT INTO legal_entities(org_id,id,needs_confirmation,created_change_mode)
            VALUES ($1,gen_random_uuid(),true,'MIGRATION') RETURNING id").bind(caller.org_id).fetch_one(&pool).await.unwrap();
        let group: uuid::Uuid = sqlx::query_scalar(r#"INSERT INTO pay_groups(org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed)
             VALUES ($1,gen_random_uuid(),$2,'Monthly','{"day":"LAST_DAY","month_offset":0,"non_business_day":"PREVIOUS"}',
             '{"start_day":"FIRST","month_offset":0}','{"start_day":"FIRST","month_offset":0}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY']) RETURNING id"#)
            .bind(caller.org_id).bind(entity).fetch_one(&pool).await.unwrap();
        sqlx::query("INSERT INTO period_locks(org_id,domain,pay_group_id,period_start,period_end,reason)
             VALUES ($1,'payroll',$2,'2026-06-01','2026-06-30','Group freeze')")
            .bind(caller.org_id).bind(group).execute(&pool).await.unwrap();
        let scoped = CloseMonth { month: "2026-06".into(), ..command.clone() };
        assert!(matches!(store.close_month(&caller, scoped).await, Err(AttendanceStoreError::Conflict)));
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
            Err(AttendanceStoreError::CloseBlocked)
        ));
        let rows = store
            .list_closes(&caller, Some(*branch.as_uuid()), receipt.month)
            .await
            .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, receipt.id);
        assert_eq!(rows[0].branch_id, None);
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn self_prepared_attendance_close_raises_finding_while_independent_closer_does_not(
    pool: PgPool,
) {
    scope_org(OrgId::one(), async {
        let org_uuid = *OrgId::one().as_uuid();
        let branch = seed_branch(&pool, "self-close", "operations").await;
        let preparer = seed_user(&pool, "Preparer", "ADMIN", branch).await;
        let independent = seed_user(&pool, "Independent", "ADMIN", branch).await;
        let employee = seed_employee(&pool, branch, preparer, "Worker").await;
        seed_entry(
            &pool,
            org_uuid,
            employee,
            preparer,
            "2026-08-10",
            "close-scope-test-batch-0001",
        )
        .await;

        let store = PgAttendanceStore::new(runtime_role_pool(&pool).await);
        // Independent closer on a separate month (no self-prepared entries) raises no finding.
        let ind_caller = CallerScope {
            org_id: org_uuid,
            user_id: *independent.as_uuid(),
            org_wide: false,
            branch_ids: vec![*branch.as_uuid()],
        };
        let ind_close = store
            .close_month(
                &ind_caller,
                CloseMonth {
                    month: "2026-09".into(),
                    branch_scope: Some(*branch.as_uuid()),
                    attest: true,
                },
            )
            .await
            .unwrap();
        let ind_findings: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM governance_findings WHERE org_id=$1 AND entity_id=$2",
        )
        .bind(org_uuid)
        .bind(ind_close.id.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(ind_findings, 0);

        // Preparer closing the month they edited raises an OPEN branch-scoped finding.
        let prep_caller = CallerScope {
            org_id: org_uuid,
            user_id: *preparer.as_uuid(),
            org_wide: false,
            branch_ids: vec![*branch.as_uuid()],
        };
        let self_close = store
            .close_month(
                &prep_caller,
                CloseMonth {
                    month: "2026-08".into(),
                    branch_scope: Some(*branch.as_uuid()),
                    attest: true,
                },
            )
            .await
            .unwrap();
        let row: (String, Option<uuid::Uuid>, Option<uuid::Uuid>, String) = sqlx::query_as(
            "SELECT detector_id, branch_id, subject_user_id, status FROM governance_findings \
             WHERE org_id=$1 AND entity_type='attendance_month_close' AND entity_id=$2",
        )
        .bind(org_uuid)
        .bind(self_close.id.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                "anomaly.self_approval".into(),
                Some(*branch.as_uuid()),
                Some(*preparer.as_uuid()),
                "OPEN".into(),
            )
        );
    })
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn finding_insert_failure_never_blocks_attendance_month_close(pool: PgPool) {
    scope_org(OrgId::one(), async {
        let org_uuid = *OrgId::one().as_uuid();
        let branch = seed_branch(&pool, "fail-open-close", "operations").await;
        let preparer = seed_user(&pool, "Preparer", "ADMIN", branch).await;
        let employee = seed_employee(&pool, branch, preparer, "Worker").await;
        seed_entry(&pool, org_uuid, employee, preparer, "2026-10-10", "close-scope-fail-open-0001").await;
        sqlx::raw_sql(
            "CREATE FUNCTION fail_finding_insert() RETURNS trigger LANGUAGE plpgsql AS \
             $$ BEGIN RAISE EXCEPTION 'forced governance_findings failure'; END $$; \
             CREATE TRIGGER trg_fail_finding_insert BEFORE INSERT ON governance_findings \
             FOR EACH ROW EXECUTE FUNCTION fail_finding_insert();",
        )
        .execute(&pool)
        .await
        .unwrap();

        let store = PgAttendanceStore::new(runtime_role_pool(&pool).await);
        let caller = CallerScope {
            org_id: org_uuid,
            user_id: *preparer.as_uuid(),
            org_wide: false,
            branch_ids: vec![*branch.as_uuid()],
        };
        let closed = store
            .close_month(
                &caller,
                CloseMonth {
                    month: "2026-10".into(),
                    branch_scope: Some(*branch.as_uuid()),
                    attest: true,
                },
            )
            .await
            .unwrap();
        let close_exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM attendance_month_closes WHERE id=$1)",
        )
        .bind(closed.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(close_exists);
        let finding_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM governance_findings WHERE org_id=$1 AND entity_id=$2",
        )
        .bind(org_uuid)
        .bind(closed.id.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(finding_count, 0);

        // Forced detection-read failure (revoked SELECT on attendance_exception_resolutions)
        // must also roll back only the savepoint and let the month close commit.
        sqlx::raw_sql("DROP TRIGGER trg_fail_finding_insert ON governance_findings; REVOKE SELECT ON attendance_exception_resolutions FROM console_rt;")
            .execute(&pool).await.unwrap();
        let read_fail_close = store
            .close_month(&caller, CloseMonth { month: "2026-11".into(), branch_scope: Some(*branch.as_uuid()), attest: true })
            .await
            .unwrap();
        let persisted: (bool, i64) = sqlx::query_as(
            "SELECT EXISTS(SELECT 1 FROM attendance_month_closes WHERE id=$1), \
             (SELECT count(*) FROM governance_findings WHERE org_id=$2 AND entity_id=$3)",
        )
        .bind(read_fail_close.id).bind(org_uuid).bind(read_fail_close.id.to_string())
        .fetch_one(&pool).await.unwrap();
        assert_eq!(persisted, (true, 0));
    })
    .await;
}

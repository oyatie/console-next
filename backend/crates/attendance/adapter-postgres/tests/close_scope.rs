// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
//! Organization closes cover each workplace without creating another snapshot,
//! and self-prepared closes enforce state-digest-bound second-person attestation.
use console_attendance_adapter_postgres::{AttendanceStoreError, PgAttendanceStore};
use console_attendance_application::{CallerScope, CloseMonth};
use console_kernel_core::OrgId;
use console_platform_request_context::scope_org;
use console_platform_test_support::{runtime_role_pool, seed_branch, seed_user};
use sqlx::PgPool;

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
            second_attestation_id: None,
        };
        let entity: uuid::Uuid = sqlx::query_scalar(
            "INSERT INTO legal_entities(org_id,id,needs_confirmation,created_change_mode)
             VALUES ($1,gen_random_uuid(),true,'MIGRATION') RETURNING id",
        )
        .bind(caller.org_id)
        .fetch_one(&pool)
        .await
        .unwrap();
        let group: uuid::Uuid = sqlx::query_scalar(
            r#"INSERT INTO pay_groups(org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed)
               VALUES ($1,gen_random_uuid(),$2,'Monthly','{"day":"LAST_DAY","month_offset":0,"non_business_day":"PREVIOUS"}',
               '{"start_day":"FIRST","month_offset":0}','{"start_day":"FIRST","month_offset":0}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY']) RETURNING id"#,
        )
        .bind(caller.org_id)
        .bind(entity)
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO period_locks(org_id,domain,pay_group_id,period_start,period_end,reason)
             VALUES ($1,'payroll',$2,'2026-06-01','2026-06-30','Group freeze')",
        )
        .bind(caller.org_id)
        .bind(group)
        .execute(&pool)
        .await
        .unwrap();
        let scoped = CloseMonth {
            month: "2026-06".into(),
            ..command.clone()
        };
        assert!(matches!(
            store.close_month(&caller, scoped).await,
            Err(AttendanceStoreError::Conflict)
        ));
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

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn self_prepared_attendance_close_requires_fresh_state_bound_second_person_attestation(
    pool: PgPool,
) {
    scope_org(OrgId::one(), async {
        let org_uuid = *OrgId::one().as_uuid();
        let branch = seed_branch(&pool, "self-close", "operations").await;
        let preparer = seed_user(&pool, "Preparer", "ADMIN", branch).await;
        let independent = seed_user(&pool, "Independent", "ADMIN", branch).await;
        let employee: uuid::Uuid = {
            let mut tx = pool.begin().await.unwrap();
            sqlx::query("SET LOCAL session_replication_role = replica")
                .execute(tx.as_mut())
                .await
                .unwrap();
            let id: uuid::Uuid = sqlx::query_scalar(
                "INSERT INTO employees (org_id,company,name,home_branch_id,source_filename,source_sheet,source_row,source_key) \
                 VALUES ($1,'TestCo','Worker',$2,'console','people',1,'emp-1') RETURNING id",
            )
            .bind(org_uuid)
            .bind(branch.as_uuid())
            .fetch_one(tx.as_mut())
            .await
            .unwrap();
            tx.commit().await.unwrap();
            id
        };
        let batch_id: uuid::Uuid = sqlx::query_scalar(
            "INSERT INTO attendance_batches \
             (org_id,source,evidence_kind,cells,created_by,idempotency_key,request_fingerprint) \
             VALUES ($1,'MANUAL','PAPER_SHEET',1,$2,'close-scope-test-batch-0001',repeat('a',64)) RETURNING id",
        )
        .bind(org_uuid)
        .bind(preparer.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO attendance_entries (org_id,batch_id,employee_id,work_date,kind,segments,created_by) \
             VALUES ($1,$2,$3,'2026-08-10','ABSENT','[]'::jsonb,$4)",
        )
        .bind(org_uuid)
        .bind(batch_id)
        .bind(employee)
        .bind(preparer.as_uuid())
        .execute(&pool)
        .await
        .unwrap();

        let store = PgAttendanceStore::new(runtime_role_pool(&pool).await);
        let ind_caller = CallerScope {
            org_id: org_uuid,
            user_id: *independent.as_uuid(),
            org_wide: false,
            branch_ids: vec![*branch.as_uuid()],
        };
        let ind_close = store
            .close_month(
                &ind_caller,
                CloseMonth::attested("2026-09", Some(*branch.as_uuid())),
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

        let prep_caller = CallerScope {
            org_id: org_uuid,
            user_id: *preparer.as_uuid(),
            org_wide: false,
            branch_ids: vec![*branch.as_uuid()],
        };
        let blocked = store
            .close_month(
                &prep_caller,
                CloseMonth::attested("2026-08", Some(*branch.as_uuid())),
            )
            .await;
        assert!(matches!(
            blocked,
            Err(AttendanceStoreError::SecondPersonRequired)
        ));

        // Self-attestation cannot satisfy the second-person requirement.
        let self_att = store
            .attest_close(&prep_caller, "2026-08", Some(*branch.as_uuid()))
            .await
            .unwrap();
        assert!(matches!(
            store
                .close_month(
                    &prep_caller,
                    CloseMonth {
                        month: "2026-08".into(),
                        branch_scope: Some(*branch.as_uuid()),
                        attest: true,
                        second_attestation_id: Some(self_att.id),
                    },
                )
                .await,
            Err(AttendanceStoreError::SecondPersonRequired)
        ));

        // Independent reviewer attests the current state digest.
        let stale_att = store
            .attest_close(&ind_caller, "2026-08", Some(*branch.as_uuid()))
            .await
            .unwrap();

        // Any edit after attestation changes state_digest and invalidates the stale attestation.
        sqlx::query(
            "INSERT INTO attendance_entries (org_id,batch_id,employee_id,work_date,kind,segments,created_by) \
             VALUES ($1,$2,$3,'2026-08-11','ABSENT','[]'::jsonb,$4)",
        )
        .bind(org_uuid)
        .bind(batch_id)
        .bind(employee)
        .bind(preparer.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
        assert!(matches!(
            store
                .close_month(
                    &prep_caller,
                    CloseMonth {
                        month: "2026-08".into(),
                        branch_scope: Some(*branch.as_uuid()),
                        attest: true,
                        second_attestation_id: Some(stale_att.id),
                    },
                )
                .await,
            Err(AttendanceStoreError::SecondPersonRequired)
        ));

        // Fresh attestation over the updated state digest allows the close and is atomically consumed.
        let fresh_att = store
            .attest_close(&ind_caller, "2026-08", Some(*branch.as_uuid()))
            .await
            .unwrap();
        assert_ne!(fresh_att.state_digest, stale_att.state_digest);

        let preflight = store
            .close_checks(
                &prep_caller,
                &CloseMonth::attested("2026-08", Some(*branch.as_uuid())),
            )
            .await
            .unwrap();
        assert!(preflight.can_close);
        assert_eq!(
            preflight.second_person_attestation.as_ref().map(|a| a.id),
            Some(fresh_att.id)
        );

        let attested_close = store
            .close_month(
                &prep_caller,
                CloseMonth {
                    month: "2026-08".into(),
                    branch_scope: Some(*branch.as_uuid()),
                    attest: true,
                    second_attestation_id: Some(fresh_att.id),
                },
            )
            .await
            .unwrap();
        assert_eq!(
            attested_close.close_guard_mode.as_deref(),
            Some("SECOND_PERSON")
        );
        assert_eq!(
            attested_close.second_attester_user_id,
            Some(*independent.as_uuid())
        );
        assert_eq!(attested_close.second_attestation_id, Some(fresh_att.id));

        let consumed_close: Option<uuid::Uuid> = sqlx::query_scalar(
            "SELECT consumed_close_id FROM attendance_close_attestations WHERE id=$1",
        )
        .bind(fresh_att.id)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(consumed_close, Some(attested_close.id));
    })
    .await;
}

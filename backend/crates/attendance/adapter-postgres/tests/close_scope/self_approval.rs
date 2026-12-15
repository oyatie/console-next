// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

async fn enroll_integrity(pool: &PgPool, org: Uuid) {
    sqlx::query(
        "INSERT INTO tenant_module_enrollments (org_id, module_key, enabled, change_ref) \
         VALUES ($1, 'integrity', true, 'test-integrity') ON CONFLICT DO NOTHING",
    )
    .bind(org)
    .execute(pool)
    .await
    .unwrap();
}

async fn count_findings(pool: &PgPool, org: Uuid, entity_id: Uuid) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM governance_findings WHERE org_id=$1 AND entity_id=$2")
        .bind(org)
        .bind(entity_id.to_string())
        .fetch_one(pool)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn self_prepared_attendance_close_respects_integrity_enrollment(pool: PgPool) {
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
            "2026-07-10",
            "close-unenrolled-0001",
        )
        .await;
        seed_entry(
            &pool,
            org_uuid,
            employee,
            preparer,
            "2026-08-10",
            "close-enrolled-0001",
        )
        .await;
        seed_entry(
            &pool,
            org_uuid,
            employee,
            preparer,
            "2026-10-10",
            "close-optout-0001",
        )
        .await;

        let store = PgAttendanceStore::new(runtime_role_pool(&pool).await);
        let prep_caller = CallerScope {
            org_id: org_uuid,
            user_id: *preparer.as_uuid(),
            org_wide: false,
            branch_ids: vec![*branch.as_uuid()],
        };
        // Unenrolled tenant: self-prepared close commits with zero findings.
        let unenrolled_close = store
            .close_month(
                &prep_caller,
                CloseMonth {
                    month: "2026-07".into(),
                    branch_scope: Some(*branch.as_uuid()),
                    attest: true,
                },
            )
            .await
            .unwrap();
        assert_eq!(
            count_findings(&pool, org_uuid, unenrolled_close.id).await,
            0
        );

        // Enroll integrity: independent close raises 0 findings; self-prepared close raises 1 OPEN finding.
        enroll_integrity(&pool, org_uuid).await;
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
        assert_eq!(count_findings(&pool, org_uuid, ind_close.id).await, 0);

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
        let row: (String, Option<Uuid>, Option<Uuid>, String) = sqlx::query_as(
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

        // Tenant opted out via module.integrity.enabled = false: zero findings written.
        sqlx::query(
            "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) \
             VALUES ($1, 'module.integrity.enabled', 'false'::jsonb, $2, 'TEST')",
        )
        .bind(org_uuid)
        .bind(preparer.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
        let optout_close = store
            .close_month(
                &prep_caller,
                CloseMonth {
                    month: "2026-10".into(),
                    branch_scope: Some(*branch.as_uuid()),
                    attest: true,
                },
            )
            .await
            .unwrap();
        assert_eq!(count_findings(&pool, org_uuid, optout_close.id).await, 0);
    })
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn approving_typed_overtime_and_closing_the_month_is_self_approval(pool: PgPool) {
    scope_org(OrgId::one(), async {
        let org_uuid = *OrgId::one().as_uuid();
        let branch = seed_branch(&pool, "typed-close", "operations").await;
        let preparer = seed_user(&pool, "Preparer", "ADMIN", branch).await;
        let typist = seed_user(&pool, "Typist", "ADMIN", branch).await;
        let employee = seed_employee(&pool, branch, preparer, "Worker").await;
        let approver = seed_employee(&pool, branch, preparer, "Approver").await;
        // Another account typed the hours; the closer only approved their overtime.
        let batch: Uuid = sqlx::query_scalar(
            "INSERT INTO attendance_batches \
             (org_id,source,evidence_kind,cells,created_by,idempotency_key,request_fingerprint) \
             VALUES ($1,'MANUAL','PAPER_SHEET',1,$2,'typed-close-0001',repeat('a',64)) RETURNING id",
        )
        .bind(org_uuid)
        .bind(typist.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
        let entry: Uuid = sqlx::query_scalar(
            "INSERT INTO attendance_entries (org_id,batch_id,employee_id,work_date,kind,segments,declared,created_by) \
             VALUES ($1,$2,$3,'2026-11-10','DECLARED','[]'::jsonb,'{\"plain\":480,\"overtime\":120}'::jsonb,$4) RETURNING id",
        )
        .bind(org_uuid).bind(batch).bind(employee).bind(typist.as_uuid())
        .fetch_one(&pool).await.unwrap();
        sqlx::query(
            "INSERT INTO attendance_declared_overtime_approvals \
             (org_id,employee_id,work_date,entry_id,minutes,approver_employee_id,reason,recorded_by,idempotency_key,request_fingerprint) \
             VALUES ($1,$2,'2026-11-10',$3,120,$4,'Supervisor confirmed the sheet',$5,'typed-approval-0001',repeat('b',64))",
        )
        .bind(org_uuid).bind(employee).bind(entry).bind(approver).bind(preparer.as_uuid())
        .execute(&pool).await.unwrap();
        enroll_integrity(&pool, org_uuid).await;
        let store = PgAttendanceStore::new(runtime_role_pool(&pool).await);
        let close = store
            .close_month(
                &CallerScope {
                    org_id: org_uuid,
                    user_id: *preparer.as_uuid(),
                    org_wide: false,
                    branch_ids: vec![*branch.as_uuid()],
                },
                CloseMonth {
                    month: "2026-11".into(),
                    branch_scope: Some(*branch.as_uuid()),
                    attest: true,
                },
            )
            .await
            .unwrap();
        assert_eq!(count_findings(&pool, org_uuid, close.id).await, 1);
    })
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn finding_insert_failure_never_blocks_attendance_month_close(pool: PgPool) {
    scope_org(OrgId::one(), async {
        let org_uuid = *OrgId::one().as_uuid();
        enroll_integrity(&pool, org_uuid).await;
        let branch = seed_branch(&pool, "fail-open-close", "operations").await;
        let preparer = seed_user(&pool, "Preparer", "ADMIN", branch).await;
        let employee = seed_employee(&pool, branch, preparer, "Worker").await;
        seed_entry(
            &pool,
            org_uuid,
            employee,
            preparer,
            "2026-10-10",
            "close-scope-fail-open-0001",
        )
        .await;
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
        let close_exists: bool =
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM attendance_month_closes WHERE id=$1)")
                .bind(closed.id)
                .fetch_one(&pool)
                .await
                .unwrap();
        assert!(close_exists);
        assert_eq!(count_findings(&pool, org_uuid, closed.id).await, 0);

        // Forced detection-read failure (revoked SELECT on attendance_substitutions, which only
        // the detection reads) must also roll back only the savepoint and let the month close commit.
        sqlx::raw_sql(
            "DROP TRIGGER trg_fail_finding_insert ON governance_findings; \
             REVOKE SELECT ON attendance_substitutions FROM console_rt;",
        )
        .execute(&pool)
        .await
        .unwrap();
        let read_fail_close = store
            .close_month(
                &caller,
                CloseMonth {
                    month: "2026-11".into(),
                    branch_scope: Some(*branch.as_uuid()),
                    attest: true,
                },
            )
            .await
            .unwrap();
        let persisted: (bool, i64) = sqlx::query_as(
            "SELECT EXISTS(SELECT 1 FROM attendance_month_closes WHERE id=$1), \
             (SELECT count(*) FROM governance_findings WHERE org_id=$2 AND entity_id=$3)",
        )
        .bind(read_fail_close.id)
        .bind(org_uuid)
        .bind(read_fail_close.id.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(persisted, (true, 0));
    })
    .await;
}

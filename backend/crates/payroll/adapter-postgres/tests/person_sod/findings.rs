// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn decider_own_payroll_line_raises_finding_and_finding_failure_never_blocks_approval(
    pool: PgPool,
) {
    let org = OrgId::from_uuid(Uuid::new_v4());
    let maker = seed_org_and_super_admin(&pool, *org.as_uuid(), "payroll-own-line").await;
    enroll_integrity(&pool, org).await;
    let (maker_emp, _) = person_fixtures::bind_user_to_distinct_person(&pool, maker).await;
    let approver = seed_active_user(&pool, *org.as_uuid(), "ADMIN", "approver").await;
    let (approver_emp, approver_person) =
        person_fixtures::bind_user_to_distinct_person(&pool, approver).await;
    let alias_user = seed_active_user(&pool, *org.as_uuid(), "ADMIN", "approver-alias").await;
    let alias_emp = person_fixtures::bind_user_to_person(&pool, alias_user, approver_person).await;
    let rt = runtime_role_pool(&pool).await;

    let seed_run = |month: &'static str, line_emp: Uuid, key: &'static str| {
        let pool = pool.clone();
        async move {
            let run: Uuid = sqlx::query_scalar(
                "INSERT INTO payroll_draft_runs (org_id,period_start,period_end,source_label,status,created_by,submitted_by) \
                 VALUES ($1,$2::date,$2::date+27,$3,'SUBMITTED',$4,$4) RETURNING id",
            )
            .bind(org.as_uuid())
            .bind(month)
            .bind(key)
            .bind(maker.as_uuid())
            .fetch_one(&pool)
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,employee_display_name,employee_company) \
                 VALUES ($1,$2,$3,$4,'Worker','ACME')",
            )
            .bind(org.as_uuid())
            .bind(run)
            .bind(line_emp)
            .bind(key)
            .execute(&pool)
            .await
            .unwrap();
            run
        }
    };
    let approve = |run: Uuid| {
        let rt = rt.clone();
        async move {
            let mut tx = rt.begin().await.unwrap();
            sqlx::query("SELECT set_config('app.current_org',$1,true)")
                .bind(org.to_string())
                .execute(tx.as_mut())
                .await
                .unwrap();
            decide_run_in_tx(&mut tx, run, *approver.as_uuid(), "APPROVE", None)
                .await
                .unwrap();
            tx.commit().await.unwrap();
        }
    };
    for (month, line_emp, key, expect_finding) in [
        ("2026-05-01", maker_emp, "other-worker", false),
        ("2026-06-01", approver_emp, "direct-self", true),
        ("2026-07-01", alias_emp, "same-person-alias", true),
    ] {
        let run = seed_run(month, line_emp, key).await;
        approve(run).await;
        let evidence: Option<Value> = sqlx::query_scalar(
            "SELECT evidence FROM governance_findings WHERE org_id=$1 AND entity_type='payroll_draft_run' AND entity_id=$2",
        )
        .bind(org.as_uuid())
        .bind(run.to_string())
        .fetch_optional(&pool)
        .await
        .unwrap();
        assert_eq!(evidence.is_some(), expect_finding, "{key}");
        if let Some(ev) = evidence {
            assert_eq!(ev["self_prepared"]["own_line_in_run"], true, "{key}");
        }
    }

    let finding_count = |run: Uuid| {
        let pool = pool.clone();
        async move {
            sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM governance_findings WHERE org_id=$1 AND entity_id=$2",
            )
            .bind(org.as_uuid())
            .bind(run.to_string())
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    sqlx::raw_sql(
        "CREATE FUNCTION fail_payroll_finding() RETURNS trigger LANGUAGE plpgsql AS \
         $$ BEGIN RAISE EXCEPTION 'forced governance_findings failure'; END $$; \
         CREATE TRIGGER trg_fail_payroll_finding BEFORE INSERT ON governance_findings \
         FOR EACH ROW EXECUTE FUNCTION fail_payroll_finding();",
    )
    .execute(&pool)
    .await
    .unwrap();
    let run = seed_run("2026-08-01", approver_emp, "fail-open-write").await;
    approve(run).await;
    assert_eq!(snapshot(&pool, run).await.0["status"], "APPROVED");
    assert_eq!(finding_count(run).await, 0);

    // Forced detection-read failure (no SELECT on who resolved an exception, which the approval
    // itself does not read) must roll back only the savepoint and let the approval commit cleanly.
    sqlx::raw_sql(
        "DROP TRIGGER trg_fail_payroll_finding ON governance_findings; \
         REVOKE SELECT ON payroll_run_exceptions FROM console_rt; \
         GRANT SELECT (id, org_id, run_id, line_id, employee_id, kind, status, detail, carried_from_run_id) \
            ON payroll_run_exceptions TO console_rt;",
    )
    .execute(&pool)
    .await
    .unwrap();
    let read_fail_run = seed_run("2026-09-01", approver_emp, "fail-open-read").await;
    approve(read_fail_run).await;
    assert_eq!(snapshot(&pool, read_fail_run).await.0["status"], "APPROVED");
    assert_eq!(finding_count(read_fail_run).await, 0);

    // Tenant opted out via module.integrity.enabled = false writes zero findings.
    sqlx::raw_sql("GRANT SELECT ON payroll_run_exceptions TO console_rt;")
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) \
         VALUES ($1, 'module.integrity.enabled', 'false'::jsonb, $2, 'TEST')",
    )
    .bind(org.as_uuid())
    .bind(maker.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let optout_run = seed_run("2026-10-01", approver_emp, "opt-out").await;
    approve(optout_run).await;
    assert_eq!(snapshot(&pool, optout_run).await.0["status"], "APPROVED");
    assert_eq!(finding_count(optout_run).await, 0);
}

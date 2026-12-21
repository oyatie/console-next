// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// Revoke while the recipient's document is emitted, before issuance commits.
/// A DB trigger makes the interleaving deterministic without a production hook.
pub(super) async fn assert_second_gate(
    pool: &PgPool,
    rt: &PgPool,
    keys: &Keys,
    org: OrgId,
    actor: UserId,
    run: Uuid,
    token: &str,
) {
    sqlx::raw_sql(
        "CREATE FUNCTION revoke_pay_on_payslip() RETURNS trigger
         LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,public AS $$
         BEGIN
           UPDATE public.access_grants SET status='REVOKED',revoked_at=now(),revoked_by=granted_by
           WHERE org_id=NEW.org_id AND status='ACTIVE' AND account_id=(
             SELECT submitted_by FROM public.payroll_draft_runs WHERE id=NEW.source_id::uuid);
           RETURN NEW;
         END $$;",
    )
    .execute(pool)
    .await
    .unwrap();
    sqlx::raw_sql(
        "CREATE TRIGGER revoke_pay_on_payslip AFTER INSERT ON inbox_docs
         FOR EACH ROW WHEN (NEW.kind='payslip')
         EXECUTE FUNCTION revoke_pay_on_payslip()",
    )
    .execute(pool)
    .await
    .unwrap();
    let (status, denied) = send(
        rt,
        keys,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/issue-payslips"),
        token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
    assert_eq!(denied["error"]["code"], "forbidden");
    let state: String = sqlx::query_scalar("SELECT status FROM payroll_draft_runs WHERE id=$1")
        .bind(run)
        .fetch_one(pool)
        .await
        .unwrap();
    assert_eq!(
        state, "PAID",
        "revocation must prevent the ISSUED transition"
    );
    for query in [
        "SELECT count(*) FROM inbox_docs WHERE source_id=$1::text AND kind='payslip'",
        "SELECT count(*) FROM payroll_payslip_deliveries WHERE run_id=$1",
        "SELECT count(*) FROM audit_events WHERE target_id=$1::text AND action='payroll_run.payslip_issue'",
    ] {
        let count: i64 = sqlx::query_scalar(query)
            .bind(run)
            .fetch_one(pool)
            .await
            .unwrap();
        assert_eq!(
            count, 0,
            "refused issuance cannot expose payslips, delivery links or audit"
        );
    }
    let emits: i64 =
        sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE action='inbox_doc.emit'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(
        emits, 0,
        "inbox audits must roll back with refused issuance"
    );
    sqlx::raw_sql(
        "DROP TRIGGER revoke_pay_on_payslip ON inbox_docs; DROP FUNCTION revoke_pay_on_payslip();",
    )
    .execute(pool)
    .await
    .unwrap();
    pay_view::grant_manage(pool, org, actor, None).await;
}

pub(super) async fn assert_missing_recipient(pool: &PgPool, org: OrgId, run: Uuid) {
    let mut tx = pool.begin().await.unwrap();
    // rls-arming: ok owner adds an unlinked calculation alongside the journey's linked recipient.
    let line: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_lines(org_id,run_id,employee_source_key,employee_display_name,employee_company)
         VALUES ($1,$2,'unlinked','Unlinked','Company') RETURNING id"
    ).bind(org.as_uuid()).bind(run).fetch_one(tx.as_mut()).await.unwrap();
    sqlx::query("INSERT INTO payroll_line_calculations(org_id,run_id,line_id,version,gross_won,deductions,total_deductions_won,net_won,tax_table_version)
                 SELECT $1,$2,$3,version,100,'[]',0,100,tax_table_version FROM payroll_current_line_calculations WHERE run_id=$2 ORDER BY version DESC,line_id LIMIT 1")
        .bind(org.as_uuid()).bind(run).bind(line).execute(tx.as_mut()).await.unwrap();
    sqlx::query("SET LOCAL ROLE console_rt")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let stale: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM payroll_current_line_calculations WHERE line_id=$1",
    )
    .bind(line)
    .fetch_one(tx.as_mut())
    .await
    .unwrap();
    assert_eq!(
        stale, 0,
        "a blocked line cannot expose an older calculation"
    );
    sqlx::query("UPDATE payroll_draft_lines SET calculation_status='READY_FOR_REVIEW' WHERE id=$1")
        .bind(line)
        .execute(tx.as_mut())
        .await
        .unwrap();
    let (_, deliverable) =
        console_payroll_adapter_postgres::lifecycle::load_payslip_issuance_in_tx(&mut tx, run)
            .await
            .expect("mixed linked + unlinked lines must deliver linked recipients");
    assert_eq!(deliverable.len(), 1);
    assert_ne!(deliverable[0].line_id, line);
    let summary = console_payroll_adapter_postgres::lifecycle::payslip_delivery_in_tx(
        &mut tx, run, None, None,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(summary.unlinked_employees.len(), 1);
    assert_eq!(summary.unlinked_employees[0].line_id, line);
    assert_eq!(
        summary.unlinked_employees[0].employee_display_name,
        "Unlinked"
    );
    tx.rollback().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn partial_issuance_reissues_after_linking_and_refuses_when_nobody_is_deliverable(
    pool: PgPool,
) {
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let org = OrgId::one();
    seed_org(&pool, org).await;

    let manager = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, manager, None).await;
    let token = keys.token(&pool, manager, org, "EXECUTIVE").await;

    let alice = seed_employee(&pool, org, "Alice").await;
    let bob = seed_employee(&pool, org, "Bob").await;
    let run = seed_run(&pool, org, manager).await;
    seed_period_lock(&pool, org).await;

    // Seed calculation and move directly to PAID with release gate (only unlinked Bob).
    let bob_line: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_lines \
         (org_id, run_id, employee_id, employee_source_key, employee_display_name, \
          employee_company, gross_pay_source_present, nts_tax_row_status, calculation_status) \
         VALUES ($1, $2, $3, $4, 'Bob', 'SAE', true, 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW') \
         RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(run)
    .bind(bob)
    .bind(format!("src-{bob}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_line_calculations \
         (org_id, run_id, line_id, version, gross_won, deductions, total_deductions_won, net_won, tax_table_version) \
         VALUES ($1, $2, $3, 1, 3000000, '[]'::jsonb, 373300, 2626700, 'NTS-2026-v1')",
    )
    .bind(org.as_uuid())
    .bind(run)
    .bind(bob_line)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("UPDATE payroll_draft_runs SET status = 'PAID' WHERE id = $1")
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    register_release_gate(&pool, run).await;

    // 1. 0-deliverable refusal: only unlinked Bob exists -> 409 no_deliverable_payslips, run stays PAID.
    let (status, refused) = send(
        &rt,
        &keys,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/issue-payslips"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["error"]["code"], "no_deliverable_payslips");
    let run_status: String =
        sqlx::query_scalar("SELECT status FROM payroll_draft_runs WHERE id = $1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(run_status, "PAID");

    // 2. Mixed linked (Alice) + unlinked (Bob): succeeds for Alice, reports Bob in unlinked_employees.
    let _alice_user = seed_user(&pool, org, "MEMBER", Some(alice)).await;
    let alice_line: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_lines \
         (org_id, run_id, employee_id, employee_source_key, employee_display_name, \
          employee_company, gross_pay_source_present, nts_tax_row_status, calculation_status) \
         VALUES ($1, $2, $3, $4, 'Alice', 'SAE', true, 'VERIFIED_SOURCE_ROW', 'READY_FOR_REVIEW') \
         RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(run)
    .bind(alice)
    .bind(format!("src-{alice}"))
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_line_calculations \
         (org_id, run_id, line_id, version, gross_won, deductions, total_deductions_won, net_won, tax_table_version) \
         VALUES ($1, $2, $3, 1, 3000000, '[]'::jsonb, 373300, 2626700, 'NTS-2026-v1')",
    )
    .bind(org.as_uuid())
    .bind(run)
    .bind(alice_line)
    .execute(&pool)
    .await
    .unwrap();

    let (status, partial) = send(
        &rt,
        &keys,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/issue-payslips"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{partial}");
    assert_eq!(partial["issued"], 1);
    assert_eq!(partial["unlinked_employees"].as_array().unwrap().len(), 1);
    assert_eq!(
        partial["unlinked_employees"][0]["employee_display_name"],
        "Bob"
    );

    let (status, delivery) = send(
        &rt,
        &keys,
        "GET",
        &format!("/api/v1/payroll/runs/{run}/payslip-delivery"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{delivery}");
    assert_eq!(delivery["issued"], 1);
    assert_eq!(delivery["unlinked_employees"].as_array().unwrap().len(), 1);
    // Each delivery names its person, not only the ids a screen would have to look up.
    assert_eq!(
        delivery["items"][0]["employee_display_name"], "Alice",
        "{delivery}"
    );
    assert!(
        delivery["items"][0].get("employee_number").is_some(),
        "{delivery}"
    );

    // 3. Re-issue after linking Bob on the ISSUED run delivers ONLY Bob (no duplicates).
    let _bob_user = seed_user(&pool, org, "MEMBER", Some(bob)).await;
    let (status, reissued) = send(
        &rt,
        &keys,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/issue-payslips"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{reissued}");
    assert_eq!(reissued["issued"], 2);
    assert_eq!(reissued["unlinked_employees"], json!([]));
    let docs: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM inbox_docs WHERE kind = 'payslip' AND source_id = $1",
    )
    .bind(run.to_string())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(docs, 2);

    // Subsequent re-issue with nobody left returns 409 no_deliverable_payslips.
    let (status, done) = send(
        &rt,
        &keys,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/issue-payslips"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::CONFLICT, "{done}");
    assert_eq!(done["error"]["code"], "no_deliverable_payslips");
}

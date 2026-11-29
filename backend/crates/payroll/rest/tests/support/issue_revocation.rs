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
    // The caller retries with renewed authority and proves delivery is deduplicated.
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
    let result =
        console_payroll_adapter_postgres::lifecycle::load_payslip_issuance_in_tx(&mut tx, run)
            .await;
    assert!(
        matches!(result, Err(console_payroll_adapter_postgres::lifecycle::LifecycleError::InvalidState(message)) if message.contains("1 calculated payroll line"))
    );
    tx.rollback().await.unwrap();
}

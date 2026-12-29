// SPDX-License-Identifier: LicenseRef-Proprietary
//! What an interval was paid before: found among all runs, taken off what it owes now, and looked at again when the
//! run is approved.
use super::*;

/// Gives the runs that `which` names a state another step would have led to.
async fn mark(pool: &PgPool, status: &str, which: &str) {
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "BEGIN; SET LOCAL session_replication_role=replica; \
         UPDATE payroll_draft_runs SET status='{status}' WHERE {which}; COMMIT"
    )))
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn imported_and_approved_overtime_settle_once_and_arrears_link_to_paid_line(pool: PgPool) {
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let (employee, entry, evidence) = approved_hour(&pool).await;
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    let reviewer = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    pay_view::grant_manage(&pool, org, reviewer, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let reviewer_token = keys.token(&pool, reviewer, org, "EXECUTIVE").await;
    seed_period_lock(&pool, org).await;
    let first = closed(&pool, &rt, &keys, &token, actor, employee).await;
    let row = |imported: i64, entitlement: i64, due: i64| {
        json!({"employee_id":employee,"source_ref":"VERIFIED-JUNE","expected_revision":0,
        "payroll":{"monthly_gross_pay_won":3000000,"base_pay_won":3000000-due,"overtime_pay_won":due,
          "nts_tax_row":{"table_version":"verified","monthly_income_tax_won":74350,"local_income_tax_won":7430}},
        "reconciliation":{"imported_gross_won":3000000-due+imported,"items":[{
          "work":{"employee_id":employee,"work_date":"2026-06-02","from_minutes":1080,"to_minutes":1140,
          "entry_id":entry,"evidence_kind":"DECISION","evidence_id":evidence},
          "pay_component":"OVERTIME","imported_won":imported,"entitlement_won":entitlement}]}})
    };
    let post = |run, command: String, data: Option<Value>| {
        let rt = &rt;
        let token = &token;
        let keys = &keys;
        async move {
            send(
                rt,
                keys,
                "POST",
                &format!("/api/v1/payroll/runs/{run}/{command}"),
                token,
                data,
            )
            .await
        }
    };
    let batch = |row: Value| Some(json!({"wage_sources":[row]}));
    let mut input = row(50000, 50000, 50000);
    let mut monthly = input.clone();
    monthly.as_object_mut().unwrap().remove("reconciliation");
    let (status, detail) = post(first, "wage-sources".into(), batch(monthly)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let exception: Uuid = sqlx::query_scalar(
        "SELECT id FROM payroll_run_exceptions WHERE run_id=$1 AND kind='OVERTIME_ALLOWANCE'",
    )
    .bind(first)
    .fetch_one(&pool)
    .await
    .unwrap();
    let resolve = format!("exceptions/{exception}/resolve");
    let confirm = |shown: &Value| {
        let version = &shown["decision_version"];
        Some(json!({"action":"CONFIRM", "expected_version": version}))
    };
    assert_eq!(
        post(first, resolve.clone(), confirm(&detail)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    input["expected_revision"] = json!(1);
    let mut stale = input.clone();
    stale["reconciliation"]["items"][0]["work"]["entry_id"] = json!(Uuid::new_v4());
    assert_eq!(
        post(first, "wage-sources".into(), batch(stale)).await.0,
        StatusCode::CONFLICT
    );
    // No schedule planned this hour, so none can stand for it.
    let mut planned = input.clone();
    planned["reconciliation"]["items"][0]["work"]["evidence_kind"] = json!("SCHEDULE");
    assert_eq!(
        post(first, "wage-sources".into(), batch(planned)).await.0,
        StatusCode::CONFLICT
    );
    let (status, detail) = post(first, "wage-sources".into(), batch(input.clone())).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["gross_won"], 3000000);
    let receipt: (Uuid, i64, i64) = sqlx::query_as(
        "SELECT id,due_won,adjustment_won FROM payroll_overtime_settlements WHERE run_id=$1",
    )
    .bind(first)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((receipt.1, receipt.2), (50000, 0));
    let (status, detail) = post(first, resolve, confirm(&detail)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let second = closed(&pool, &rt, &keys, &token, actor, employee).await;
    assert_eq!(
        post(
            second,
            "wage-sources".into(),
            batch(row(50000, 50000, 50000))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    let (status, submitted) = post(first, "submit".into(), None).await;
    assert_eq!(status, StatusCode::OK, "{submitted}");
    let approve = |run: Uuid, submitted: Value| {
        let (rt, keys, token) = (&rt, &keys, &reviewer_token);
        let version = &submitted["decision_version"];
        let approval = json!({"decision":"APPROVE", "expected_version": version});
        async move {
            let uri = format!("/api/v1/payroll/runs/{run}/decision");
            send(rt, keys, "POST", &uri, token, Some(approval)).await
        }
    };
    let (status, detail) = approve(first, submitted).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let when = (OffsetDateTime::now_utc() + Duration::days(1))
        .format(&Rfc3339)
        .unwrap();
    assert_eq!(
        post(
            first,
            "schedule-disbursement".into(),
            Some(json!({"scheduled_at":when}))
        )
        .await
        .0,
        StatusCode::CREATED
    );
    for state in ["SUBMITTED_TO_BANK", "PAID"] {
        let (status, detail) = post(
            first,
            "disbursement/attest".into(),
            Some(json!({"status":state})),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{detail}");
    }
    let (status, detail) = post(
        second,
        "wage-sources".into(),
        batch(row(50000, 55000, 5000)),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["gross_won"], 3000000);
    let settled = |run: Uuid| {
        sqlx::query_as::<_, (Uuid, Option<Uuid>, i64, i64, i64)>(
            "SELECT id,prior_id,prior_won,due_won,adjustment_won FROM payroll_overtime_settlements WHERE run_id=$1",
        )
        .bind(run)
        .fetch_one(&pool)
    };
    let paid = settled(second).await.unwrap();
    assert_eq!(
        (paid.1, paid.2, paid.3, paid.4),
        (Some(receipt.0), 50000, 5000, 5000)
    );
    // With both runs paid, a third owes what is above the higher of them. Rejected, it counts for nothing.
    let mut run = second;
    for status in ["PAID", "REJECTED"] {
        mark(&pool, status, "status<>'PAID'").await;
        run = closed(&pool, &rt, &keys, &token, actor, employee).await;
        let input = batch(row(55000, 60000, 5000));
        let (code, detail) = post(run, "wage-sources".into(), input).await;
        assert_eq!(code, StatusCode::OK, "{detail}");
        let owed = settled(run).await.unwrap();
        assert_eq!((owed.1, owed.2, owed.3), (Some(paid.0), 55000, 5000));
    }
    let mut less = row(55000, 52000, 0);
    less["expected_revision"] = json!(1);
    let (code, refusal) = post(run, "wage-sources".into(), batch(less)).await;
    assert_eq!(code, StatusCode::CONFLICT, "{refusal}");
    let said = refusal.to_string();
    assert!(said.contains("below previously settled pay"), "{said}");
    // What it was measured by is no longer paid when it comes to the approval.
    let (code, submitted) = post(run, "submit".into(), None).await;
    assert_eq!(code, StatusCode::OK, "{submitted}");
    mark(&pool, "REJECTED", &format!("id='{second}'")).await;
    let (code, refusal) = approve(run, submitted).await;
    assert_eq!(code, StatusCode::CONFLICT, "{refusal}");
    let said = refusal.to_string();
    assert!(said.contains("prior payment changed"), "{said}");
}

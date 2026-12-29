// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn rejected_work_requires_a_hold_while_undisputed_salary_proceeds(pool: PgPool) {
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let w = attendance::world(pool.clone()).await;
    let employee = w.people[0];
    let date = date!(2026 - 06 - 02);
    let entry = recorded_day(&w, employee, date).await;
    // rls-arming: ok owner seeds an application actually rejected before the recorded shift.
    let rejection: Uuid = sqlx::query_scalar("INSERT INTO attendance_overtime_approvals
        (org_id,employee_id,work_date,from_minutes,to_minutes,approver_employee_id,method_code,evidence,recorded_by,
        recorded_at,decision_kind,decision_reason,idempotency_key,request_fingerprint)
        VALUES($1,$2,$3,1080,1140,$4,'IN_APP','[]',$5,'2026-06-01T01:00:00Z','PRIOR_REJECTED',
        'Application declined','rejected-application',repeat('a',64)) RETURNING id")
        .bind(w.org).bind(employee).bind(date).bind(w.people[1]).bind(w.admin).fetch_one(&pool).await.unwrap();
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    seed_period_lock(&pool, org).await;
    let run = closed(&pool, &rt, &keys, &token, actor, employee).await;
    let root = format!("/api/v1/payroll/runs/{run}");
    let payroll = json!({"monthly_gross_pay_won":3000000,"base_pay_won":3000000,"overtime_pay_won":0,
      "nts_tax_row":{"table_version":"verified","monthly_income_tax_won":74350,"local_income_tax_won":7430}});
    let sources = format!("{root}/wage-sources");
    let undisputed = |revision: i32| {
        json!({"employee_id":employee,"source_ref":"JUNE-UNDISPUTED",
            "expected_revision":revision,"payroll":payroll})
    };
    // Without the gross pay it was taken from, the source leaves open whether the overtime is in it.
    let unverified = Some(json!({"wage_sources":[undisputed(0)]}));
    let (status, detail) = send(&rt, &keys, "POST", &sources, &token, unverified).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let list = format!("{root}/exceptions");
    let (status, asked) = send(&rt, &keys, "GET", &list, &token, None).await;
    assert_eq!(status, StatusCode::OK, "{asked}");
    let id = asked["items"][0]["id"].as_str().unwrap();
    let hold = Some(json!({"action":"HOLD","reason":"Pay base salary first",
        "expected_version":asked["decision_version"]}));
    let answer = format!("{list}/{id}/resolve");
    let (status, refused) = send(&rt, &keys, "POST", &answer, &token, hold).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"]["code"], "payroll_held_overtime_unverified");
    let mut verified = undisputed(1);
    verified["reconciliation"] = json!({"imported_gross_won":3000000,"items":[]});
    let verified = Some(json!({"wage_sources":[verified]}));
    let (status, detail) = send(&rt, &keys, "POST", &sources, &token, verified).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let (status, exceptions) = send(
        &rt,
        &keys,
        "GET",
        &format!("{root}/exceptions"),
        &token,
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{exceptions}");
    let exc = &exceptions["items"][0];
    let held = &exc["detail"]["attendance_holds"][0];
    assert_eq!(held["entry_id"], json!(entry));
    assert_eq!(held["prior_rejection_id"], json!(rejection));
    assert_eq!(held["settlement_state"], "DISPUTED");
    let resolve = format!("{root}/exceptions/{}/resolve", exc["id"].as_str().unwrap());
    assert_eq!(
        send(
            &rt,
            &keys,
            "POST",
            &resolve,
            &token,
            Some(json!({"action":"CONFIRM", "expected_version": exceptions["decision_version"]}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        send(&rt, &keys, "POST", &format!("{root}/submit"), &token, None)
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (status, detail) = send(
        &rt,
        &keys,
        "POST",
        &resolve,
        &token,
        Some(
            json!({"action":"HOLD","reason":"Pay base salary while actual overtime is reviewed",
            "expected_version": exceptions["decision_version"]}),
        ),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let (status, detail) = send(&rt, &keys, "POST", &format!("{root}/submit"), &token, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["lines"][0]["gross_won"], 3000000);
    assert_eq!(detail["lines"][0]["overtime_pay_won"], 0);
}

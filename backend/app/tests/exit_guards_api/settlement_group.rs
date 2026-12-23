// SPDX-License-Identifier: LicenseRef-Proprietary
//! A settlement whose employee's pay group changes while it is being saved.
use super::*;

/// The leaver moved to a second pay group and is still on the first one's October run. A close
/// takes them off it while the settlement waits.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_pay_group_changed_during_the_wait_is_refused_with_its_code(pool: PgPool) {
    let (c, employee) = fixture(&pool).await;
    let case = report(&c, &employee, Some("PERSONAL")).await;
    let case = format!("/api/v1/hr/exit-cases/{}", case["id"].as_str().unwrap());
    let second = http_support::add_user(&pool, c.org, &["SUPER_ADMIN"]).await;
    let second = ctx(&pool, c.org, second, &["SUPER_ADMIN"], None).await;
    let hr = json!({"signoffs": acks()});
    let hq = json!({"hq_confirmation": true});
    let plan = json!({"kind":"FINAL_PAY","planned_pay_date":"2026-10-14","expected_pay_date":null});
    for (by, method, step, body) in [
        (&c, "POST", "confirm", hr),
        (&second, "POST", "confirm", hq),
        (&c, "PUT", "payment-date", plan),
    ] {
        let path = format!("{case}/{step}");
        let (status, response) = by.call(method, &path, Some(body)).await;
        assert!(status.is_success(), "{step}: {response}");
    }
    let employee: Uuid = employee.parse().unwrap();
    let entity = pay_group(&pool, employee).await;
    // rls-arming: ok owner stages the first group's run and moves the leaver to a second group.
    sqlx::query(
        "WITH first AS (SELECT * FROM pay_groups WHERE legal_entity_id = $1), \
         second AS (INSERT INTO pay_groups (org_id, id, legal_entity_id, name, pay_date_rule, base_period, variable_period, \
             proration, channel, sensitive, pay_basis_allowed) \
           SELECT org_id, gen_random_uuid(), legal_entity_id, 'Second pay', pay_date_rule, base_period, variable_period, \
             proration, channel, sensitive, pay_basis_allowed FROM first RETURNING org_id, id), \
         moved AS (INSERT INTO employee_pay_group_assignments (org_id, employee_id, pay_group_id, effective_from) \
           SELECT org_id, $2, id, '2026-01-02' FROM second), \
         run AS (INSERT INTO payroll_draft_runs (org_id, kind, pay_group_id, attribution_month, pay_date, period_start, \
             period_end, variable_period_start, variable_period_end, source_label, status) \
           SELECT org_id, 'REGULAR', id, '2026-10-01', '2026-10-30', '2026-10-01', '2026-10-31', '2026-10-01', '2026-10-31', \
             'October', 'STAGED' FROM first RETURNING org_id, id) \
         INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, employee_display_name, \
           employee_company, gross_pay_source_present, net_pay_source_present, bank_account_registered, calculation_status) \
         SELECT org_id, id, $2, 'seed', 'Synthetic', 'Synthetic Co.', true, true, true, 'BLOCKED_LEGAL_GATE' FROM run",
    )
    .bind(entity)
    .bind(employee)
    .execute(&pool)
    .await
    .unwrap();
    let mut close = running_close(&pool, entity).await;
    sqlx::query("UPDATE payroll_draft_lines SET calculation_status = 'VOID'")
        .execute(close.as_mut())
        .await
        .unwrap();

    let path = format!("{case}/payment-runs");
    let submission = c.call("POST", &path, Some(settlement_statement()));
    let settled = overlap(&pool, close, submission, std::future::ready(())).await;
    assert!(settled.overlapped);
    let (status, response) = settled.first;
    assert_eq!(status, StatusCode::CONFLICT, "{response}");
    assert_eq!(
        response["error"]["code"], "settlement_pay_group_changed",
        "{response}"
    );
    for written in [
        "payroll_exit_payment_statements",
        "payroll_line_calculations",
    ] {
        assert_eq!(http_support::count(&pool, written, c.org).await, 0);
    }
    assert_eq!(
        http_support::audits(&pool, c.org, "employee.exit.submit_payment").await,
        0
    );
}

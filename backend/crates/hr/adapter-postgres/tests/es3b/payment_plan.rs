// SPDX-License-Identifier: LicenseRef-Proprietary
use super::settlement::{group, settled};
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn company_payment_plan_is_scoped_audited_and_bounded_per_component(pool: PgPool) {
    use console_hr_adapter_postgres::exits::payment_plan::{ExitPaymentPlanRequest, PaymentKind};
    let f = fixture(pool, true).await;
    let (a, wa) = f.entity(1).await;
    let (_, wb) = f.entity(1).await;
    f.place(a, wa[0]).await;
    f.record(group(&day(-2), wb[0], settled())).await.unwrap();
    let case = f.cases().await[0].0;
    let command = |date: String, expected: Option<String>| ExitPaymentPlanRequest {
        kind: PaymentKind::FinalPay,
        planned_pay_date: date,
        expected_pay_date: expected,
    };
    // The case has HR confirmation only. Neither an active item nor a date
    // makes it eligible for the HQ settlement manager's command.
    let err =
        f.hr.plan_exit_payment_date(
            f.principal.clone(),
            case,
            command(day(0), None),
            |_, _, _| Box::pin(async { Ok(None) }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.status.as_u16(), 409);
    seed(&f.owner, f.org, format!("UPDATE employee_exit_cases SET status='HQ_CONFIRMED' WHERE id='{case}';
        UPDATE lifecycle_case_items SET status='OPEN' WHERE case_id='{case}' AND item_key='X6';
        UPDATE statutory_rules SET release_disposition='RELEASED',review_receipt_ref='test-review' WHERE code='FINAL_PAY_DUE_DAYS';")).await;
    for offset in [-3, 12] {
        let err =
            f.hr.plan_exit_payment_date(
                f.principal.clone(),
                case,
                command(day(offset), None),
                |_, _, _| Box::pin(async { Ok(None) }),
            )
            .await
            .unwrap_err();
        assert_eq!(
            err.status.as_u16(),
            422,
            "outside the released window: {err:?}"
        );
    }
    for _ in 0..2 {
        f.hr.plan_exit_payment_date(
            f.principal.clone(),
            case,
            command(day(0), None),
            |_, _, _| Box::pin(async { Ok(None) }),
        )
        .await
        .unwrap();
    }
    let err =
        f.hr.plan_exit_payment_date(
            f.principal.clone(),
            case,
            command(day(1), None),
            |_, _, _| Box::pin(async { Ok(None) }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.status.as_u16(), 409);
    f.hr.plan_exit_payment_date(
        f.principal.clone(),
        case,
        command(day(1), Some(day(0))),
        |_, _, _| Box::pin(async { Ok(None) }),
    )
    .await
    .unwrap();
    let register = console_compliance_adapter_postgres::PgComplianceStore::new(f.owner.clone())
        .statutory_register()
        .await
        .unwrap();
    let response =
        f.hr.exit_case(f.principal.clone(), case, &register)
            .await
            .unwrap();
    let deadlines = response.settlement_deadlines.unwrap();
    assert_eq!(deadlines[0].planned_pay_date, Some(day(1)));
    assert_eq!(deadlines[1].planned_pay_date, None);
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id=$1 AND action='employee.exit.payment_plan'",
    )
    .bind(f.org)
    .fetch_one(&f.owner)
    .await
    .unwrap();
    assert_eq!(audits, 2);
}

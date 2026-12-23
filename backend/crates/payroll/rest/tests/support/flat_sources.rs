// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

fn verified_tax(income: i64, local: i64) -> Value {
    json!({"table_version":"verified-june","monthly_income_tax_won":income,"local_income_tax_won":local})
}

/// A source that states amounts and no items is paid what it states. The figures below are
/// what the calculation gave before items existed: they never move with the itemized path.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_source_without_items_pays_and_withholds_as_before(pool: PgPool) {
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let run = seed_run(&pool, org, actor).await;
    // Name, source and [gross, base, overtime, meal, taxable, retro, [pension, health,
    // long-term care, employment insurance, income tax, local income tax], net].
    let cases = [
        (
            "Salary",
            json!({"monthly_gross_pay_won":3000000,"base_pay_won":3000000,
                "nts_tax_row":verified_tax(74350, 7430)}),
            json!([
                3000000,
                3000000,
                null,
                null,
                null,
                0,
                [142500, 107850, 14170, 27000, 74350, 7430],
                2626700
            ]),
        ),
        (
            "Allowances",
            json!({"monthly_gross_pay_won":3412345,"base_pay_won":3000000,"overtime_pay_won":142345,
                "meal_allowance_won":200000,"nts_tax_row":verified_tax(89990, 8990)}),
            json!([
                3412345,
                3000000,
                142345,
                200000,
                3212345,
                0,
                [162070, 122670, 16110, 30711, 89990, 8990],
                2981804
            ]),
        ),
        (
            "Gross only",
            json!({"monthly_gross_pay_won":2543211,"nts_tax_row":verified_tax(31230, 3120)}),
            json!([
                2543211,
                null,
                null,
                null,
                null,
                0,
                [120790, 91420, 12010, 22888, 31230, 3120],
                2261753
            ]),
        ),
        (
            "Resident",
            json!({"monthly_gross_pay_won":3000000,"base_pay_won":2800000,"meal_allowance_won":200000,
                "taxable_won":2800000,"pension_standard_monthly_income_won":2950000,
                "resident_monthly_annex":{"withholding_wage_won":2800000,"family_count":3,
                    "children_8_to_20":1,"election_percent":100,"secondary_workplace":false,
                    "local_discard_sub_ten_won":true}}),
            json!([
                3000000,
                2800000,
                null,
                200000,
                2800000,
                0,
                [140120, 107850, 14170, 27000, 4350, 430],
                2706080
            ]),
        ),
        (
            "Late pay",
            json!({"monthly_gross_pay_won":3000000,"base_pay_won":3000000,
                "nts_tax_row":verified_tax(74350, 7430)}),
            json!([
                3012345,
                3000000,
                null,
                null,
                3000000,
                12345,
                [142500, 107850, 14170, 27000, 74350, 7430],
                2639045
            ]),
        ),
    ];
    let mut sources = Vec::new();
    for (name, payroll, _) in &cases {
        let employee = seed_employee(&pool, org, name).await;
        sqlx::query(
            "INSERT INTO payroll_draft_lines (org_id,run_id,employee_id,employee_source_key,
            employee_display_name,employee_company,attendance_event_count)
            VALUES ($1,$2,$3,$4,$4,'SAE',1)",
        )
        .bind(org.as_uuid())
        .bind(run)
        .bind(employee)
        .bind(name)
        .execute(&pool)
        .await
        .unwrap();
        if *name == "Late pay" {
            sqlx::query(
                "INSERT INTO payroll_retro_adjustments
                 (org_id,run_id,employee_id,adjustment_kind,source_period,reason,
                  delta_base_won,delta_overtime_won,delta_other_taxable_won,delta_nontaxable_won,created_by)
                 VALUES ($1,$2,$3,'RETRO','2026-05','Late allowance',0,0,0,12345,$4)",
            )
            .bind(org.as_uuid())
            .bind(run)
            .bind(employee)
            .bind(actor.as_uuid())
            .execute(&pool)
            .await
            .unwrap();
        }
        sources.push(
            json!({"employee_id":employee,"expected_revision":0,"source_ref":"FLAT",
            "payroll":payroll}),
        );
    }
    seed_period_lock(&pool, org).await;
    for (step, body) in [
        ("close-attendance", json!({"attest":true})),
        ("wage-sources", json!({"wage_sources":sources})),
    ] {
        let path = format!("/api/v1/payroll/runs/{run}/{step}");
        let (status, detail) = send(&rt, &keys, "POST", &path, &token, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        for line in detail["lines"].as_array().unwrap() {
            assert!(line.get("earning_items").is_none(), "{line}");
        }
    }
    for (name, _, expected) in cases {
        let paid: Value = sqlx::query_scalar(
            "SELECT jsonb_build_array(c.gross_won,c.base_pay_won,c.overtime_pay_won,c.meal_allowance_won,
                 c.taxable_won,c.retro_adjustment_won,
                 (SELECT jsonb_agg(d->'amount_won' ORDER BY n) FROM jsonb_array_elements(c.deductions)
                    WITH ORDINALITY AS a(d,n)),
                 c.net_won)
             FROM payroll_line_calculations c JOIN payroll_draft_lines l ON l.id=c.line_id
             WHERE c.run_id=$1 AND l.employee_display_name=$2 AND c.earning_items IS NULL",
        )
        .bind(run)
        .bind(name)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(paid, expected, "{name}");
    }
}

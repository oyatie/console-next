// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// One press records that somebody asked to pay the pension of the month they start in, or whether they go on after 60,
/// with who pressed it, and calculates the run; a later calculation keeps it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_pension_that_is_not_owed_is_asked_for_on_the_run(pool: PgPool) {
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let employee = seed_employee(&pool, org, "Alice").await;
    sqlx::query("UPDATE employees SET hire_on = '2026-06-15' WHERE id = $1")
        .bind(employee)
        .execute(&pool)
        .await
        .unwrap();
    let run = seed_run(&pool, org, actor).await;
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, employee_display_name, \
           employee_company, attendance_event_count) VALUES ($1, $2, $3, 'emp-a', 'Alice', 'SAE', 1)",
    )
    .bind(org.as_uuid())
    .bind(run)
    .bind(employee)
    .execute(&pool)
    .await
    .unwrap();
    seed_period_lock(&pool, org).await;
    let press = |path: &'static str, body: Option<Value>| {
        let uri = format!("/api/v1/payroll/runs/{run}/{path}");
        let (rt, keys, token) = (&rt, &keys, &token);
        async move { send(rt, keys, "POST", &uri, token, body).await }
    };
    let row = json!({"employee_id": employee, "expected_revision": 0, "source_ref": "June",
        "payroll": {"monthly_gross_pay_won": 3_200_000,
            "nts_tax_row": {"table_version": "reviewed", "monthly_income_tax_won": 74350, "local_income_tax_won": 7430}}});
    let wish = |who: Uuid, wished: bool| Some(json!({"employee_ids": [who], "wished": wished}));
    const WISH: &str = "pension-wish";
    for (path, body, wished, won) in [
        (
            "close-attendance",
            Some(json!({"attest": true})),
            false,
            None,
        ),
        (
            "wage-sources",
            Some(json!({"wage_sources": [row]})),
            false,
            Some(0),
        ),
        (WISH, wish(employee, true), true, Some(152_000)),
        ("calculate", None, true, Some(152_000)),
        (WISH, wish(employee, false), false, Some(0)),
    ] {
        let (status, detail) = press(path, body).await;
        assert_eq!(status, StatusCode::OK, "{path}: {detail}");
        let Some(won) = won else { continue };
        let line = &detail["lines"][0];
        let pension = &line["deductions"][0];
        assert_eq!(pension["code"], "NATIONAL_PENSION");
        assert_eq!(pension["amount_won"], json!(won), "{path}");
        let by_wish = wished.then_some("FIRST_MONTH");
        assert_eq!(pension["by_wish"].as_str(), by_wish, "{path}");
    }

    sqlx::query(
        "UPDATE employees SET birth_date = '1960-01-01', hire_on = '2025-01-01' WHERE id = $1",
    )
    .bind(employee)
    .execute(&pool)
    .await
    .unwrap();
    // The answer of the first month would still stand: nobody has said anything of the years after 60.
    sqlx::query("UPDATE payroll_draft_lines SET pension_wished = NULL WHERE run_id = $1")
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    let insured = json!({"employee_id": employee, "expected_revision": 1, "source_ref": "June, with a base",
        "payroll": {"monthly_gross_pay_won": 3_200_000, "pension_standard_monthly_income_won": 3_200_000,
            "nts_tax_row": {"table_version": "reviewed", "monthly_income_tax_won": 74350, "local_income_tax_won": 7430}}});
    for (path, body, won, because, by_wish, asks) in [
        ("calculate", None, 0, Some("OVER_60"), None, None),
        (
            "wage-sources",
            Some(json!({"wage_sources": [insured]})),
            0,
            Some("OVER_60"),
            None,
            Some(304_000),
        ),
        (
            WISH,
            wish(employee, true),
            304_000,
            None,
            Some("AFTER_60"),
            None,
        ),
        (WISH, wish(employee, false), 0, Some("OVER_60"), None, None),
    ] {
        let (status, detail) = press(path, body).await;
        assert_eq!(status, StatusCode::OK, "{path}: {detail}");
        let pension = &detail["lines"][0]["deductions"][0];
        assert_eq!(pension["amount_won"], json!(won), "{pension}");
        assert_eq!(pension["none_because"].as_str(), because);
        assert_eq!(pension["by_wish"].as_str(), by_wish);
        assert_eq!(pension["continues_won"].as_i64(), asks);
    }
    let stranger = json!({"employee_ids": [employee, Uuid::new_v4()], "wished": true});
    let (status, _) = press(WISH, Some(stranger)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let nobody = json!({"employee_ids": [], "wished": true});
    let (status, _) = press(WISH, Some(nobody)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let noted: Vec<(Option<Uuid>, bool)> = sqlx::query_as(
        "SELECT actor, (after_snap->>'wished')::boolean FROM audit_events \
         WHERE action = 'payroll_run.pension_wish' AND target_id = $1 AND after_snap->>'employee_id' = $2 \
         ORDER BY occurred_at",
    )
    .bind(run.to_string())
    .bind(employee.to_string())
    .fetch_all(&pool)
    .await
    .unwrap();
    let who = Some(*actor.as_uuid());
    let twice = [(who, true), (who, false)];
    assert_eq!(noted, [twice, twice].concat());
}

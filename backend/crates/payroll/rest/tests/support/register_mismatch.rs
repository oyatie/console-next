// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

fn line(detail: &Value, employee: Uuid) -> Value {
    detail["lines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|line| line["employee_id"] == json!(employee))
        .unwrap()
        .clone()
}

/// The totals and the deductions of a 3,000,000 won month with the fixture's tax row.
fn register(split: bool) -> Value {
    let mut register = json!({"gross_won":3000000,"deductions_won":373300,"net_won":2626700});
    if split {
        register["deductions"] = json!({
            "national_pension_won":142500,"health_insurance_won":107850,"long_term_care_won":14170,
            "employment_insurance_won":27000,"income_tax_won":74350,"local_income_tax_won":7430,
            "provisional_settlement_won":0,"other_deductions_won":0,
        });
    }
    register
}

fn source(employee: Uuid, revision: i32) -> Value {
    json!({"employee_id":employee,"expected_revision":revision,"source_ref":format!("PAY-{revision}"),
        "payroll":{"monthly_gross_pay_won":3000000,"base_pay_won":3000000,
            "expected_register":register(false),
            "nts_tax_row":{"table_version":"verified-june","monthly_income_tax_won":74350,
                "local_income_tax_won":7430}}})
}

/// Each person's pay is reconciled on its own line: a difference holds that person, and the
/// run with them, while everyone else is calculated.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_register_difference_holds_its_own_line_and_the_approval(pool: PgPool) {
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let submitter = seed_user(&pool, org, "EXECUTIVE", None).await;
    let decider = seed_user(&pool, org, "EXECUTIVE", None).await;
    for actor in [submitter, decider] {
        pay_view::grant_manage(&pool, org, actor, None).await;
    }
    let token = keys.token(&pool, submitter, org, "EXECUTIVE").await;
    let decider_token = keys.token(&pool, decider, org, "EXECUTIVE").await;
    let run = seed_run(&pool, org, submitter).await;
    let mut people = Vec::new();
    for name in ["Alice", "Bob"] {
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
        people.push(employee);
    }
    let (alice, bob) = (people[0], people[1]);
    seed_period_lock(&pool, org).await;
    let act = |step: &'static str, token: String, body: Option<Value>| {
        let (rt, keys) = (&rt, &keys);
        async move {
            let path = format!("/api/v1/payroll/runs/{run}/{step}");
            send(rt, keys, "POST", &path, &token, body).await
        }
    };
    let close = Some(json!({"attest":true}));
    let (status, detail) = act("close-attendance", token.clone(), close).await;
    assert_eq!(status, StatusCode::OK, "{detail}");

    // One wrong expected amount in a file refuses the file and says whose it is.
    let mut wrong = source(bob, 0);
    wrong["payroll"]["expected_register"]["net_won"] = json!(2626701);
    wrong["payroll"]["expected_register"]["deductions_won"] = json!(373299);
    let file = json!({"wage_sources":[source(alice, 0), wrong]});
    let (status, refused) = act("wage-sources", token.clone(), Some(file)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
    assert_eq!(refused["error"]["code"], "payroll_register_mismatch");
    assert_eq!(
        refused["error"]["details"],
        json!({"employee_id":bob,"employee_display_name":"Bob"})
    );
    let stored: i64 =
        sqlx::query_scalar("SELECT count(*) FROM payroll_wage_sources WHERE run_id=$1")
            .bind(run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored, 0);

    let file = json!({"wage_sources":[source(alice, 0), source(bob, 0)]});
    let (status, detail) = act("wage-sources", token.clone(), Some(file)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["calculation"]["calculated_lines"], 2);

    // Pay recorded after the register was reviewed moves Alice's totals only.
    sqlx::query(
        "INSERT INTO payroll_retro_adjustments
         (org_id,run_id,employee_id,adjustment_kind,source_period,reason,
          delta_base_won,delta_overtime_won,delta_other_taxable_won,delta_nontaxable_won,created_by)
         VALUES ($1,$2,$3,'RETRO','2026-05','Late allowance',0,0,0,10000,$4)",
    )
    .bind(org.as_uuid())
    .bind(run)
    .bind(alice)
    .bind(submitter.as_uuid())
    .execute(&pool)
    .await
    .unwrap();
    let held = |detail: &Value, blocker: &str| {
        assert_eq!(detail["calculation"]["calculated_lines"], 1, "{detail}");
        assert_eq!(detail["calculation"]["blocked_lines"], 1);
        assert_eq!(detail["calculation"]["total_net_won"], Value::Null);
        let blocked = line(detail, alice);
        assert_eq!(blocked["blockers"], json!([blocker]));
        assert_eq!(blocked["net_won"], Value::Null);
        assert_eq!(line(detail, bob)["net_won"], 2_626_700);
    };
    let (status, detail) = act("calculate", token.clone(), None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    held(&detail, "REGISTER_MISMATCH");
    let approve = |shown: &Value| {
        Some(json!({"decision":"APPROVE", "expected_version": shown["decision_version"]}))
    };
    for (step, token, body) in [
        ("submit", token.clone(), None),
        ("decision", decider_token.clone(), approve(&detail)),
    ] {
        let (status, refused) = act(step, token, body).await;
        assert_eq!(status, StatusCode::CONFLICT, "{refused}");
        assert_eq!(refused["error"]["code"], "invalid_state");
    }

    // The reviewed figures state the new pay: the line is calculated and the run moves on.
    let mut restated = source(alice, 1);
    restated["payroll"]["expected_register"] =
        json!({"gross_won":3010000,"deductions_won":373300,"net_won":2636700});
    let file = json!({"wage_sources":[restated.clone()]});
    let (status, detail) = act("wage-sources", token.clone(), Some(file)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(line(&detail, alice)["net_won"], 2_636_700);
    assert_eq!(line(&detail, alice)["blockers"], json!([]));

    // A source stored before a check existed holds its own line too.
    let mut split = restated["payroll"].clone();
    split["expected_register"] = register(true);
    split["expected_register"]["gross_won"] = json!(3010000);
    split["expected_register"]["net_won"] = json!(2636700);
    let columns = &mut split["expected_register"]["deductions"];
    columns["income_tax_won"] = json!(74349);
    columns["local_income_tax_won"] = json!(7431);
    let mut time = restated["payroll"].clone();
    time["earnings_version"] = json!(3);
    for (key, won) in [
        ("overtime_pay_won", 0),
        ("meal_allowance_won", 0),
        ("allowance_won", 0),
    ] {
        time[key] = json!(won);
    }
    time["earnings"] = json!({"subtotal_rounding":"EXACT","items":[
        {"bucket":"BASE","code":"worked","rate_won":15000,"supplement_won":0,"divisor":1,
         "units_micros":202000000,"factor_bps":10000,"rounding":"EXACT"},
        {"bucket":"BASE","code":"late","rate_won":30000,"supplement_won":0,"divisor":1,
         "units_micros":1000000,"factor_bps":10000,"rounding":"EXACT","time_offset_for":"worked"}
    ]});
    for (revision, figures, blocker) in [
        (3, split, "REGISTER_DEDUCTIONS_MISMATCH"),
        (4, time, "EARNING_ITEMS_INVALID"),
    ] {
        // rls-arming: ok owner stores an older source. The calculation runs over HTTP.
        sqlx::query(
            "INSERT INTO payroll_wage_sources
             (org_id,run_id,employee_id,revision,source_ref,figures,verified_by)
             VALUES ($1,$2,$3,$4,'OLDER',$5,$6)",
        )
        .bind(org.as_uuid())
        .bind(run)
        .bind(alice)
        .bind(revision)
        .bind(figures)
        .bind(submitter.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
        let (status, detail) = act("calculate", token.clone(), None).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        held(&detail, blocker);
    }

    let mut last = restated;
    last["expected_revision"] = json!(4);
    last["payroll"]["earnings"] = json!({"subtotal_rounding":"EXACT","items":[
        {"bucket":"BASE","code":"salary","rate_won":3000000,"supplement_won":0,"divisor":1,
         "units_micros":1000000,"factor_bps":10000,"rounding":"EXACT"}]});
    let file = json!({"wage_sources":[last]});
    let (status, detail) = act("wage-sources", token.clone(), Some(file)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    assert_eq!(detail["calculation"]["calculated_lines"], 2);
    let (status, detail) = act("submit", token, None).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    let (status, detail) = act("decision", decider_token, approve(&detail)).await;
    assert_eq!(status, StatusCode::OK, "{detail}");
}

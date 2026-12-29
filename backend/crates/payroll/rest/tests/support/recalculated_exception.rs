// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// The overtime question of a screen that a colleague's recalculation has overtaken: it is open again under the same id,
/// with hours the reader never saw.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hours_that_a_recalculation_changed_are_not_confirmed_from_an_old_screen(pool: PgPool) {
    let (keys, org) = (Keys::generate(), OrgId::one());
    let rt = runtime_role_pool(&pool).await;
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let employee = seed_employee(&pool, org, "Alice").await;
    let run = seed_run(&pool, org, actor).await;
    let import_row = seed_verified_import_row(&pool, org).await;
    seed_calculable_line(&pool, org, run, employee, import_row).await;
    seed_period_lock(&pool, org).await;
    let root = format!("/api/v1/payroll/runs/{run}");
    let post = async |path: &str, body: Option<Value>| {
        let uri = format!("{root}/{path}");
        send(&rt, &keys, "POST", &uri, &token, body).await
    };
    let listed = async || {
        let uri = format!("{root}/exceptions");
        let (status, page) = send(&rt, &keys, "GET", &uri, &token, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        page
    };
    let calculated_with = async |hours: i32| {
        sqlx::query("UPDATE payroll_draft_lines SET overtime_hours = $2 WHERE run_id = $1")
            .bind(run)
            .bind(hours)
            .execute(&pool)
            .await
            .unwrap();
        let (status, detail) = post("calculate", None).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        listed().await
    };

    let (status, closed) = post("close-attendance", Some(json!({"attest": true}))).await;
    assert_eq!(status, StatusCode::OK, "{closed}");
    let shown = calculated_with(4).await;
    let question = &shown["items"][0];
    assert_eq!(question["detail"]["overtime_hours"], json!(4.0));
    let current = calculated_with(40).await;
    assert_eq!(current["items"][0]["id"], question["id"]);
    assert_eq!(current["items"][0]["detail"]["overtime_hours"], json!(40.0));

    let resolve = format!("exceptions/{}/resolve", question["id"].as_str().unwrap());
    let hold = json!({"action": "HOLD", "reason": "Next month"});
    for mut answer in [json!({"action": "CONFIRM"}), hold] {
        for version in [Value::Null, shown["decision_version"].clone()] {
            answer["expected_version"] = version;
            let (status, refused) = post(&resolve, Some(answer.clone())).await;
            assert_eq!(status, StatusCode::CONFLICT, "{refused}");
            assert_eq!(refused["error"]["code"], "stale_version");
        }
    }
    assert_eq!(listed().await["open"], 1);

    let version = &current["decision_version"];
    let confirm = json!({"action": "CONFIRM", "expected_version": version});
    let (status, confirmed) = post(&resolve, Some(confirm)).await;
    assert_eq!(status, StatusCode::OK, "{confirmed}");
    assert_eq!(
        &listed().await["decision_version"],
        version,
        "one answer does not refuse the next one on the same screen"
    );
}

/// Overtime paid as one sum beside overtime attendance takes neither answer; the refusal has a code of its own, and
/// the sum left in the gross pay alone makes the question answerable.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn overtime_paid_in_one_sum_is_refused_with_its_own_code_until_it_is_taken_back(
    pool: PgPool,
) {
    let (keys, org) = (Keys::generate(), OrgId::one());
    let rt = runtime_role_pool(&pool).await;
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let employee = seed_employee(&pool, org, "Alice").await;
    let run = seed_run(&pool, org, actor).await;
    let import_row = seed_verified_import_row(&pool, org).await;
    seed_calculable_line(&pool, org, run, employee, import_row).await;
    seed_period_lock(&pool, org).await;
    let root = format!("/api/v1/payroll/runs/{run}");
    let post = async |path: &str, body: Value| {
        let uri = format!("{root}/{path}");
        send(&rt, &keys, "POST", &uri, &token, Some(body)).await
    };
    let question = async || {
        let uri = format!("{root}/exceptions");
        let (status, page) = send(&rt, &keys, "GET", &uri, &token, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        (page["items"][0].clone(), page["decision_version"].clone())
    };
    let upload = async |revision: i32, overtime: Value| {
        let row = json!({"employee_id": employee, "expected_revision": revision, "source_ref": format!("PAY-{revision}"),
            "payroll": {"monthly_gross_pay_won": 3_200_240, "base_pay_won": 3_000_000, "overtime_pay_won": overtime,
            "nts_tax_row": {"table_version": "verified-june", "monthly_income_tax_won": 74_350, "local_income_tax_won": 7_430}}});
        let (status, detail) = post("wage-sources", json!({"wage_sources": [row]})).await;
        assert_eq!(status, StatusCode::OK, "{detail}");
        assert_eq!(detail["lines"][0]["gross_won"], 3_200_240);
    };
    let (status, closed) = post("close-attendance", json!({"attest": true})).await;
    assert_eq!(status, StatusCode::OK, "{closed}");

    upload(0, json!(200_240)).await;
    let (asked, version) = question().await;
    assert_eq!(asked["detail"]["requires_itemization"], true);
    let resolve = format!("exceptions/{}/resolve", asked["id"].as_str().unwrap());
    for action in ["CONFIRM", "HOLD"] {
        let answer = json!({"action": action, "reason": "Agreed", "expected_version": version});
        let (status, refused) = post(&resolve, answer).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{refused}");
        assert_eq!(refused["error"]["code"], "payroll_overtime_not_itemized");
    }

    upload(1, Value::Null).await;
    let (asked, version) = question().await;
    assert_eq!(asked["detail"]["requires_itemization"], false);
    let answer = json!({"action": "CONFIRM", "expected_version": version});
    let (status, confirmed) = post(&resolve, answer).await;
    assert_eq!(status, StatusCode::OK, "{confirmed}");
}

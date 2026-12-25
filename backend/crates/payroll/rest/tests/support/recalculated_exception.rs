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

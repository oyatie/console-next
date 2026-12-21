// SPDX-License-Identifier: LicenseRef-Proprietary
//! A bulk exit report from a workplace-scoped admin refuses each person outside the grant the
//! same way as an id that names nobody, whatever branch or alert the row also names: a row's
//! answer never tells whether that person exists or where they work.
use super::*;

fn lines() -> Value {
    json!([{ "domain": "hr_basic", "levels": ["edit"] }, { "domain": "exit", "levels": ["edit"] }])
}

fn report(items: Value) -> Value {
    json!({ "effective_exit_date": support::today_kst(), "site_manager_note": "scope check",
            "items": items })
}

/// Each row's (code, message), in order.
async fn rows(ctx: &Ctx, items: Value) -> Vec<(String, String)> {
    let (status, body) = ctx
        .call("POST", "/api/v1/hr/exit-cases/bulk", Some(report(items)))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    body["results"]
        .as_array()
        .unwrap_or_else(|| panic!("no results in {body}"))
        .iter()
        .map(|r| {
            (
                r["code"].as_str().unwrap_or("ok").to_owned(),
                r["message"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_bulk_exit_answers_an_outside_person_as_it_answers_nobody(pool: PgPool) {
    let mut w = world::world_with_lines(pool, lines()).await;
    let (_, _, outside) = w.sibling().await;
    let wp_a = w.wp_a.clone();
    let site = w.holder("WORKPLACE", Some(&wp_a)).await;
    let outside_branch: String =
        sqlx::query_scalar("SELECT home_branch_id::text FROM employees WHERE id = $1::uuid")
            .bind(&outside)
            .fetch_one(&w.pool)
            .await
            .unwrap();
    let nobody = Uuid::new_v4().to_string();

    let mut answers = rows(
        &site,
        json!([{ "employee_id": outside }, { "employee_id": nobody }]),
    )
    .await;
    // A branch named with the row, right or wrong, changes nothing.
    for branch in [&outside_branch, &w.branch_a] {
        answers.extend(
            rows(
                &site,
                json!([{ "employee_id": outside, "branch_id": branch }]),
            )
            .await,
        );
    }
    assert!(
        answers.iter().all(|a| a.0 == "out_of_scope") && answers.windows(2).all(|p| p[0] == p[1]),
        "one refusal for every row outside the grant: {answers:#?}"
    );

    // Ops, who reaches everyone, still hears that an unknown id names nobody.
    let ops = rows(&w.ops, json!([{ "employee_id": nobody }])).await;
    assert_eq!(ops[0].0, "not_found", "{ops:?}");
}

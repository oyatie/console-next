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

/// Whoever confirms the exits of a department works from what was reported: they read the reason and
/// that a written notice is due, are asked for it, and close the act with it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_confirms_a_dismissal_with_its_evidence(pool: PgPool) {
    const CODE: &str = "DISCIPLINARY_DISMISSAL";
    let mut w = world::world(pool).await;
    let (person, dept) = (w.a1.clone(), w.dept_x.clone());
    let last_day = (time::OffsetDateTime::now_utc() + time::Duration::days(120)).date();
    let exit = json!({ "employee_id": person, "effective_exit_date": last_day.to_string(),
                       "site_manager_note": "Reported by the site", "exit_reason_code": CODE });
    let case = w.ok("POST", "/api/v1/hr/exit-cases", exit).await;
    let uri = format!("/api/v1/hr/exit-cases/{}", case["id"].as_str().unwrap());
    let head = names::holding(&mut w, &[("exit", "edit", "DEPARTMENT", Some(&dept))]).await;

    let (status, seen) = head.call("GET", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{seen}");
    assert_eq!(seen["exit_reason_code"], CODE, "{seen}");
    assert_eq!(
        (&seen["involuntary"], &seen["notice_required"]),
        (&json!(true), &json!(true)),
        "{seen}"
    );
    assert_eq!(seen.get("reason_withheld"), None, "{seen}");

    let confirm = format!("{uri}/confirm");
    let mut body = json!({ "exit_reason_code": CODE, "signoffs": {
        "privacy_notice_ack": true, "korean_labor_law_ack": true,
        "payroll_cutoff_ack": true, "retirement_settlement_ack": true } });
    let (status, refused) = head.call("POST", &confirm, Some(body.clone())).await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            &json!("notice_evidence_missing")
        ),
        "{refused}"
    );
    body["dismissal_notice"] = json!({ "reason_text": "Written reason", "method": "CERTIFIED_MAIL",
        "served_on": support::today_kst(), "evidence_ref": "synthetic-receipt" });
    let (status, done) = head.call("POST", &confirm, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["status"], "HR_CONFIRMED", "{done}");
    assert_eq!(done["exit_reason_code"], CODE, "{done}");
    assert_eq!(
        done["dismissal_notice"]["evidence_ref"],
        "synthetic-receipt"
    );
}

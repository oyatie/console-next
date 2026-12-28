// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may record a pay, and what a write says about the recorded one.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_recorded_pay_changes_only_with_the_payroll_right_and_no_guess_is_confirmed(
    pool: PgPool,
) {
    let p = paid(pool).await;
    let at = p.updated_at().await;
    for won in [WON, 2_900_000] {
        let facts = json!([
            { "op": "test", "path": "/employment/base_pay_won", "value": null },
            { "op": "replace", "path": "/employment/base_pay_won", "value": won },
        ]);
        let correction = json!({ "changes": { "base_pay": won }, "reason_code": "DATA_ENTRY_ERROR",
                                 "expected_updated_at": at });
        let contract = json!({ "kind": "OPEN_ENDED", "start_date": "2026-01-02", "wage_won": won,
                               "pay_unit": "MONTHLY", "weekly_minutes": 2400, "supersedes_id": p.contract });
        for reader in [&p.hr, &p.elsewhere] {
            for (method, uri, body) in [
                ("PATCH", p.a1("/employment-facts"), &facts),
                ("PATCH", p.a1(""), &correction),
                ("POST", p.a1("/contracts"), &contract),
            ] {
                let (status, out) = reader.call(method, &uri, Some(body.clone())).await;
                assert_eq!(
                    (status, code(&out)),
                    (FORBIDDEN, "pay_right_required"),
                    "{uri}: {out}"
                );
            }
        }
    }
    // A test of the recorded amount fails as one of any other: the served record has none.
    let probe = json!([
        { "op": "test", "path": "/employment/base_pay_won", "value": WON },
        { "op": "test", "path": "/employment/probation_end_date", "value": null },
        { "op": "add", "path": "/employment/probation_end_date", "value": "2027-03-31" },
    ]);
    let (status, out) =
        p.hr.call("PATCH", &p.a1("/employment-facts"), Some(probe))
            .await;
    assert_eq!(status, StatusCode::CONFLICT, "{out}");
    assert!(!out.to_string().contains("3100000"), "{out}");
    let next = json!({ "kind": "OPEN_ENDED", "start_date": "2026-01-02", "wage_won": 3_200_000,
                       "pay_unit": "MONTHLY", "weekly_minutes": 2400, "supersedes_id": p.contract });
    let (status, out) = p
        .payroll
        .call("POST", &p.a1("/contracts"), Some(next))
        .await;
    assert_eq!(status, StatusCode::CREATED, "{out}");
    assert_eq!(p.in_force().await, (json!(3_200_000), json!("MONTHLY")));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_change_by_somebody_who_was_not_shown_the_pay_leaves_it_as_recorded(pool: PgPool) {
    let p = paid(pool).await;
    // The hours are corrected; the wage is not stated, so it stays.
    let hours = json!({ "kind": "PART_TIME", "start_date": "2026-01-02", "weekly_minutes": 1200,
                        "supersedes_id": p.contract });
    let (status, out) = p.hr.call("POST", &p.a1("/contracts"), Some(hours)).await;
    assert_eq!(status, StatusCode::CREATED, "{out}");
    assert_eq!(out["weekly_minutes"], 1200);
    assert_eq!(
        (&out["wage_won"], &out["pay_withheld"]),
        (&Value::Null, &json!(true))
    );
    assert_eq!(p.in_force().await, (json!(WON), json!("MONTHLY")));
    // Other facts are saved beside a pay that is not shown.
    let probation = json!([
        { "op": "test", "path": "/employment/probation_end_date", "value": null },
        { "op": "add", "path": "/employment/probation_end_date", "value": "2027-03-31" },
    ]);
    let (status, out) =
        p.hr.call("PATCH", &p.a1("/employment-facts"), Some(probation))
            .await;
    assert_eq!(status, StatusCode::OK, "{out}");
    assert_eq!(out["employment"]["probation_end_date"], "2027-03-31");
    assert_eq!(out["employment"]["pay_withheld"], true);
    let (_, facts) = p
        .payroll
        .call("GET", &p.a1("/employment-facts"), None)
        .await;
    assert_eq!(facts["employment"]["base_pay_won"], WON);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn whoever_registers_a_person_types_the_first_pay_once(pool: PgPool) {
    let p = paid(pool).await;
    let mut body = employee_body("A-050", &p.w.branch_a, &p.w.dept_x);
    body["base_pay"] = json!("2700000");
    let (status, made) = p.hr.call("POST", "/api/v1/employees", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert!(made["employment"].get("base_pay").is_none(), "{made}");
    assert_eq!(made["employment"]["pay_withheld"], true, "{made}");

    // Registered without an amount: the first one typed is recorded, the second needs the right.
    let mut body = employee_body("A-051", &p.w.branch_a, &p.w.dept_x);
    body.as_object_mut().unwrap().remove("base_pay");
    let (status, made) = p.hr.call("POST", "/api/v1/employees", Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{made}");
    assert!(
        made["employment"].get("pay_withheld").is_none(),
        "nothing is recorded: {made}"
    );
    let facts = format!(
        "/api/v1/employees/{}/employment-facts",
        made["employee"]["id"].as_str().unwrap()
    );
    let first = |won: i64| {
        json!([
            { "op": "test", "path": "/employment/base_pay_won", "value": null },
            { "op": "add", "path": "/employment/base_pay_won", "value": won },
            { "op": "test", "path": "/employment/pay_unit", "value": null },
            { "op": "add", "path": "/employment/pay_unit", "value": "MONTHLY" },
        ])
    };
    let (status, out) = p.hr.call("PATCH", &facts, Some(first(2_800_000))).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    let (status, out) = p.hr.call("PATCH", &facts, Some(first(2_900_000))).await;
    assert_eq!(
        (status, code(&out)),
        (FORBIDDEN, "pay_right_required"),
        "{out}"
    );
    let (_, recorded) = p.payroll.call("GET", &facts, None).await;
    assert_eq!(recorded["employment"]["base_pay_won"], 2_800_000);
}

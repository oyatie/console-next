// SPDX-License-Identifier: LicenseRef-Proprietary
//! What each read of the staff record serves of the pay.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_card_leaves_the_pay_out(pool: PgPool) {
    let p = paid(pool).await;
    p.each("GET", &p.a1(""), None, |card, open| {
        let employment = &card["employment"];
        assert_eq!(employment.get("base_pay").is_some(), open, "{employment}");
        assert_eq!(
            employment.get("pay_withheld").is_some(),
            !open,
            "{employment}"
        );
    })
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_employment_facts_leave_the_pay_out(pool: PgPool) {
    let p = paid(pool).await;
    p.each("GET", &p.a1("/employment-facts"), None, |facts, open| {
        let employment = &facts["employment"];
        let (won, unit) = if open {
            (json!(WON), json!("MONTHLY"))
        } else {
            (Value::Null, Value::Null)
        };
        assert_eq!(employment["base_pay_won"], won);
        assert_eq!(employment["pay_unit"], unit);
        assert_eq!(
            employment.get("pay_withheld").is_some(),
            !open,
            "{employment}"
        );
    })
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_contracts_leave_the_pay_out(pool: PgPool) {
    let p = paid(pool).await;
    p.each("GET", &p.a1("/contracts"), None, |list, open| {
        let row = &list["items"][0];
        assert_eq!(
            row["weekly_minutes"], 2400,
            "the contract itself stays open"
        );
        assert_eq!(row.get("wage_won"), open.then_some(&json!(WON)));
        assert_eq!(row.get("pay_unit"), open.then_some(&json!("MONTHLY")));
        assert_eq!(row.get("pay_withheld").is_some(), !open, "{row}");
    })
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_change_history_leaves_the_pay_out(pool: PgPool) {
    let p = paid(pool).await.with_history().await;
    p.each("GET", &p.a1("/corrections"), None, |ledger, open| {
        let row = (ledger["items"].as_array().unwrap().iter())
            .find(|item| item["field"] == "base_pay")
            .expect("the change itself stays in the history");
        assert_eq!(row["after"].is_null(), !open, "{row}");
        assert_eq!(row["before"].is_null(), !open, "{row}");
    })
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_certificate_states_the_pay_only_with_the_payroll_right(pool: PgPool) {
    let p = paid(pool).await;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO hr_certificates (org_id, employee_id, certificate_year, seq, certificate_no, kind, \
                                      items, purpose, snapshot, issued_by) \
         VALUES ($1, $2::uuid, 2026, 1, 'HR-2026-000001', 'EMPLOYMENT', '{wage}', 'For a bank', $3, $4) RETURNING id",
    )
    .bind(p.w.org)
    .bind(&p.w.a1)
    .bind(json!({ "name": "Employee one", "issuer": "Sample Company", "seal_text": "Chief Executive",
                  "wage": { "won": "3100000", "unit": "MONTHLY" } }))
    .bind(p.w.ops.user.as_uuid())
    .fetch_one(&p.w.pool)
    .await
    .unwrap();
    p.each(
        "GET",
        &format!("/api/v1/hr/certificates/{id}"),
        None,
        |paper, open| {
            assert_eq!(paper["items"], json!(["wage"]));
            assert_eq!(paper["snapshot"].get("wage").is_some(), open, "{paper}");
        },
    )
    .await;
    let issue = json!({ "employee_id": p.w.a1, "kind": "EMPLOYMENT", "items": ["wage"], "purpose": "For a bank" });
    for reader in [&p.hr, &p.elsewhere] {
        let (status, out) = reader
            .call("POST", "/api/v1/hr/certificates", Some(issue.clone()))
            .await;
        assert_eq!(
            (status, code(&out)),
            (FORBIDDEN, "pay_right_required"),
            "{out}"
        );
    }

    // Asked again under the same key, the paper answers like the first time.
    let uri = "/api/v1/hr/certificate-settings";
    let numbers = json!({ "legal_entity_id": p.w.le_a, "prefix": "CERT", "width": 6,
                          "seal_text": "Chief Executive", "expected_version": 0 });
    let (status, out) = p.w.ops.call("PUT", uri, Some(numbers)).await;
    assert_eq!(status, StatusCode::OK, "{out}");
    let uri = "/api/v1/hr/certificates";
    let (status, first) = p.payroll.call("POST", uri, Some(issue.clone())).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert!(first["snapshot"].get("wage").is_some(), "{first}");
    let (_, again) = p.payroll.retry("POST", uri, Some(issue)).await;
    assert_eq!(again["snapshot"], first["snapshot"], "{again}");
}

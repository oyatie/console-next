// SPDX-License-Identifier: LicenseRef-Proprietary
//! Requests and group corrections that name another pay.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_request_for_another_pay_is_read_and_decided_with_the_payroll_right(pool: PgPool) {
    let p = paid(pool).await;
    let asked = json!({
        "kind": "PROFILE_CORRECTION", "subject_type": "EMPLOYEE", "subject_id": p.w.a1,
        "payload": { "changes": { "base_pay": 3_300_000, "job": "Settlement" } }, "reason_code": "CORRECTION",
        "note": "3300000 from next month on",
    });
    let request = p.w.ok("POST", "/api/v1/change-requests", asked).await;
    let id = request["id"].as_str().unwrap();
    let list = format!("/api/v1/change-requests?id={id}");
    p.each("GET", &list, None, |page, open| {
        let changes = &page["items"][0]["payload"]["changes"];
        assert_eq!(changes["job"], "Settlement", "the other values stay open");
        assert_eq!(changes["base_pay"].is_null(), !open, "{changes}");
        let note = &page["items"][0]["note"];
        assert_eq!(note.is_null(), !open, "a note may name the amount: {note}");
        assert!(open || !page.to_string().contains("3300000"), "{page}");
    })
    .await;
    for (reader, may) in [(&p.hr, false), (&p.elsewhere, false), (&p.payroll, true)] {
        let (_, page) = reader.call("GET", &list, None).await;
        assert_eq!(page["items"][0]["can_review"], may, "{page}");
    }
    let decide = format!("/api/v1/change-requests/{id}/decide");
    for decision in ["APPLY", "DECLINE"] {
        let body = json!({ "decision": decision, "reason_code": "CHECKED" });
        let (status, out) = p.hr.call("POST", &decide, Some(body)).await;
        assert_eq!(
            (status, code(&out)),
            (FORBIDDEN, "pay_right_required"),
            "{out}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_group_correction_does_not_show_or_confirm_the_pay(pool: PgPool) {
    let p = paid(pool).await;
    let uri = "/api/v1/employees/corrections/bulk/preview";
    let sheet = |won: i64| {
        json!({ "reason_code": "DATA_ENTRY_ERROR",
                "rows": [{ "employee_id": p.w.a1, "changes": { "base_pay": won } }] })
    };
    // The recorded amount and another one get the same answer.
    for won in [WON, 2_900_000] {
        for reader in [&p.hr, &p.elsewhere] {
            let (status, out) = reader.call("POST", uri, Some(sheet(won))).await;
            assert_eq!(status, StatusCode::OK, "{out}");
            assert_eq!(out["rows"][0]["outcome"], "REFUSED", "{out}");
            assert_eq!(
                out["rows"][0]["refusals"][0]["code"], "pay_right_required",
                "{out}"
            );
            assert_eq!(out["rows"][0]["refusals"][0]["field"], "base_pay", "{out}");
        }
    }
    let (_, out) = p.payroll.call("POST", uri, Some(sheet(2_900_000))).await;
    assert_eq!(out["rows"][0]["fields"][0]["before"], "3100000", "{out}");
}

/// Until a person is placed in a pay group, a company with a sensitive group may mean that one.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_who_may_belong_to_the_sensitive_group_is_closed_to_payroll_without_it(
    pool: PgPool,
) {
    let p = paid(pool).await;
    let asked = json!({
        "kind": "PROFILE_CORRECTION", "subject_type": "EMPLOYEE", "subject_id": p.w.a1,
        "payload": { "changes": { "base_pay": 3_300_000 } }, "reason_code": "CORRECTION",
    });
    p.w.ok("POST", "/api/v1/change-requests", asked).await;
    // The amount on the card, and the request among the things to do.
    let open = async || {
        let (_, card) = p.payroll.call("GET", &p.a1(""), None).await;
        let (_, todo) = (p
            .payroll
            .call("GET", "/api/v1/me/action-inbox?limit=50", None))
        .await;
        let asked = (todo["items"].as_array().unwrap().iter())
            .any(|item| item["id"].as_str().unwrap().starts_with("hr_request:"));
        (card["employment"].get("base_pay").is_some(), asked)
    };
    assert_eq!(open().await, (true, true));
    let group = async |name: &str, sensitive: bool| -> Uuid {
        sqlx::query_scalar(
            "INSERT INTO pay_groups (org_id, id, legal_entity_id, name, pay_date_rule, base_period, variable_period, \
                                     proration, channel, sensitive, pay_basis_allowed) \
             VALUES ($1, gen_random_uuid(), $2::uuid, $3, \
                     '{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}', \
                     '{\"start_day\":\"FIRST\",\"month_offset\":0}', '{\"start_day\":\"FIRST\",\"month_offset\":0}', \
                     'CALENDAR_DAYS', 'ATTESTATION_ONLY', $4, ARRAY['MONTHLY']) RETURNING id",
        )
        .bind(p.w.org)
        .bind(&p.w.le_a)
        .bind(name)
        .bind(sensitive)
        .fetch_one(&p.w.pool)
        .await
        .unwrap()
    };
    group("Executives", true).await;
    assert_eq!(open().await, (false, false), "in no group yet");
    let staff = group("Staff", false).await;
    // rls-arming: ok owner places the person in the other group.
    sqlx::query(
        "INSERT INTO employee_pay_group_assignments (org_id, employee_id, pay_group_id, effective_from) \
         VALUES ($1, $2::uuid, $3, '2026-01-02')",
    )
    .bind(p.w.org)
    .bind(&p.w.a1)
    .bind(staff)
    .execute(&p.w.pool)
    .await
    .unwrap();
    assert_eq!(
        open().await,
        (true, true),
        "placed outside the sensitive group"
    );
}

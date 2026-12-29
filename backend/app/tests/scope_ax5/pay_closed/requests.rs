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
    // Opened, the request shows the recorded pay beside the one asked for: both stay closed.
    let opened = format!("/api/v1/change-requests/{id}/values");
    p.each("GET", &opened, None, |out, open| {
        let changes = out["changes"].as_array().unwrap();
        let of = |field: &str| changes.iter().find(|c| c["field"] == field).unwrap();
        assert_eq!(of("job")["after"], "Settlement", "{out}");
        assert_eq!(of("base_pay")["after"].is_null(), !open, "{out}");
        assert!(open || of("base_pay")["before"].is_null(), "{out}");
        assert!(open || !out.to_string().contains("3300000"), "{out}");
    })
    .await;
    let (_, out) = p.payroll.call("GET", &opened, None).await;
    assert!(out.to_string().contains(&WON.to_string()), "{out}");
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

pub(super) async fn pay_group(w: &World, name: &str, sensitive: Option<bool>) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO pay_groups (org_id, id, legal_entity_id, name, pay_date_rule, base_period, variable_period, \
                                 proration, channel, sensitive, pay_basis_allowed) \
         VALUES ($1, gen_random_uuid(), $2::uuid, $3, \
                 '{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}', \
                 '{\"start_day\":\"FIRST\",\"month_offset\":0}', '{\"start_day\":\"FIRST\",\"month_offset\":0}', \
                 'CALENDAR_DAYS', 'ATTESTATION_ONLY', $4, ARRAY['MONTHLY']) RETURNING id",
    )
    .bind(w.org)
    .bind(&w.le_a)
    .bind(name)
    .bind(sensitive)
    .fetch_one(&w.pool)
    .await
    .unwrap()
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
    pay_group(&p.w, "Executives", Some(true)).await;
    assert_eq!(open().await, (false, false), "in no group yet");
    let staff = pay_group(&p.w, "Staff", Some(false)).await;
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

/// Whoever may decide the pay of others, but not of the sensitive group, is no second person for it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_sensitive_pay_waits_only_for_somebody_who_may_decide_it(pool: PgPool) {
    let mut p = paid(pool).await;
    let lines = json!([{ "domain": "hr_basic", "levels": ["edit"] },
                       { "domain": "pay", "levels": ["view", "edit"] },
                       { "domain": "sensitive", "levels": ["view", "edit"] }]);
    let role = p.w.role("Executive payroll", lines).await;
    let first = account(&mut p.w, &[(&role, "TENANT", None)]).await;
    // The payroll holder has a staff record, and holds the roles long enough to be somebody's second person.
    let payroll = p.payroll.user.as_uuid();
    sqlx::query("UPDATE users SET employee_id = $2::uuid WHERE id = $1")
        .bind(payroll)
        .bind(&p.w.a2)
        .execute(&p.w.pool)
        .await
        .unwrap();
    for sql in [
        "UPDATE access_roles SET updated_at = now() - interval '400 days' \
          WHERE id IN (SELECT role_id FROM access_grants WHERE account_id = $1)",
        "UPDATE authz_grant_ledger SET occurred_at = now() - interval '400 days' WHERE user_id = $1",
        "INSERT INTO authz_grant_ledger (org_id, user_id, grant_kind, grant_ref, event, source, channel) \
         SELECT org_id, user_id, grant_kind, grant_ref, 'NOTICE_DELIVERED', 'NOTIFIER', 'IN_APP' \
           FROM authz_grant_ledger WHERE user_id = $1 AND grant_kind = 'ACCESS_GRANT' AND event = 'GRANTED'",
    ] {
        let mut tx = p.w.pool.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(&mut *tx)
            .await
            .unwrap();
        let done = sqlx::query(sql).bind(payroll).execute(&mut *tx).await;
        assert!(done.unwrap().rows_affected() > 0, "{sql}");
        tx.commit().await.unwrap();
    }
    // rls-arming: ok owner lets the company have corrections approved.
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) \
         VALUES ($1, 'approval.policy.people_correction', '\"route\"', $2, 'TEST')",
    )
    .bind(p.w.org)
    .bind(first.user.as_uuid())
    .execute(&p.w.pool)
    .await
    .unwrap();
    let path = async || {
        let body = json!({ "reason_code": "DATA_ENTRY_ERROR",
                           "rows": [{ "employee_id": p.w.a1, "changes": { "base_pay": 3_300_000 } }] });
        let uri = "/api/v1/employees/corrections/bulk/preview";
        let (status, out) = first.call("POST", uri, Some(body)).await;
        assert_eq!(status, StatusCode::OK, "{out}");
        out["rows"][0]["fields"][0]["path"].clone()
    };
    assert_eq!(path().await, "SECOND_PERSON", "an ordinary pay");
    // A group from before the mark counts as sensitive until somebody says it is not.
    let group = pay_group(&p.w, "Executives", None).await;
    for (sensitive, answer) in [
        (None, "SOLE_HOLDER_REVIEW"),
        (Some(true), "SOLE_HOLDER_REVIEW"),
        (Some(false), "SECOND_PERSON"),
    ] {
        sqlx::query("UPDATE pay_groups SET sensitive = $2 WHERE id = $1")
            .bind(group)
            .bind(sensitive)
            .execute(&p.w.pool)
            .await
            .unwrap();
        assert_eq!(path().await, answer, "{sensitive:?}");
    }
}

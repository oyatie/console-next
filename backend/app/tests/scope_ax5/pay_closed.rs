// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a person is paid stays closed to whoever keeps the staff records without the payroll right.
//! Each read is made by four accounts that may all edit the record: without a payroll right, with one
//! for another department, with one, and the person themselves. The first two get the record without the
//! amount, and no write of theirs tells them whether they guessed it.
use super::*;
use crate::support::{add_user, app_config, ctx, keys, role_pool, token};
use console_app::{AppState, DatabaseDependency, build_router};

const WON: i64 = 3_100_000;

struct Paid {
    w: World,
    /// May edit every staff record, and nothing about payroll.
    hr: Ctx,
    /// The same, with payroll for the other department.
    elsewhere: Ctx,
    /// The same, with payroll for everyone.
    payroll: Ctx,
    /// The person, who also keeps staff records.
    own: Ctx,
    contract: String,
}

async fn account(w: &mut World, roles: &[(&Value, &str, Option<&str>)]) -> Ctx {
    let user = add_user(&w.pool, w.org, &[]).await;
    for (role, kind, node) in roles {
        w.grant(user, role, kind, *node).await;
    }
    ctx(&w.pool, w.org, user, &[], None).await
}

/// a1 is paid 3,100,000 a month, corrected once and written in a contract.
async fn paid(pool: PgPool) -> Paid {
    let records = json!([{ "domain": "hr_basic", "levels": ["edit"] }]);
    let mut w = world::world_in_setup(pool, records.clone()).await;
    let a1 = format!("/api/v1/employees/{}", w.a1);
    let (_, card) = w.ops.call("GET", &a1, None).await;
    let correction = json!({
        "changes": { "base_pay": WON, "pay_unit": "MONTHLY" }, "reason_code": "DATA_ENTRY_ERROR",
        "expected_updated_at": card["employee"]["updated_at"],
    });
    w.ok("PATCH", &a1, correction).await;
    let contract = w
        .ok(
            "POST",
            &format!("{a1}/contracts"),
            json!({ "kind": "OPEN_ENDED", "start_date": "2026-01-02", "wage_won": WON,
                    "pay_unit": "MONTHLY", "weekly_minutes": 2400 }),
        )
        .await;
    go_live::go_live(&w.pool, w.org).await;
    let hr = w.role("HR records", records).await;
    let pay = json!([{ "domain": "pay", "levels": ["view", "edit"] }]);
    let pay = w.role("Payroll", pay).await;
    let other = w.dept_y.clone();
    let everyone = (&hr, "TENANT", None);
    let accounts = [
        account(&mut w, &[everyone]).await,
        account(&mut w, &[everyone, (&pay, "DEPARTMENT", Some(&other))]).await,
        account(&mut w, &[everyone, (&pay, "TENANT", None)]).await,
        account(&mut w, &[everyone]).await,
    ];
    let [hr, elsewhere, payroll, own] = accounts;
    sqlx::query("UPDATE users SET employee_id = $2::uuid WHERE id = $1")
        .bind(own.user.as_uuid())
        .bind(&w.a1)
        .execute(&w.pool)
        .await
        .unwrap();
    Paid {
        contract: contract["id"].as_str().unwrap().to_owned(),
        w,
        hr,
        elsewhere,
        payroll,
        own,
    }
}

impl Paid {
    fn a1(&self, below: &str) -> String {
        format!("/api/v1/employees/{}{below}", self.w.a1)
    }

    /// Reads `uri` as each account and gives `at` of the answer to `check` with whether pay is open.
    async fn each(
        &self,
        method: &str,
        uri: &str,
        body: Option<Value>,
        check: impl Fn(&Value, bool),
    ) {
        for (who, reader, open) in [
            ("no payroll right", &self.hr, false),
            ("payroll of another department", &self.elsewhere, false),
            ("payroll", &self.payroll, true),
            ("their own record", &self.own, true),
        ] {
            let (status, out) = reader.call(method, uri, body.clone()).await;
            assert_eq!(status, StatusCode::OK, "{who}: {out}");
            if !open {
                let text = out.to_string();
                assert!(!text.contains("3100000"), "{who}: {text}");
                assert!(!text.contains("3000000"), "{who}: {text}");
            }
            check(&out, open);
        }
    }

    /// The four readers where the change history is released.
    async fn with_history(mut self) -> Self {
        let keys = keys();
        let toggle = ("CONSOLE_RELEASE_TOGGLES", "hr-corrections".to_owned());
        let runtime = role_pool(&self.w.pool, "console_rt", None).await;
        let state = AppState::new(
            app_config(&keys, [toggle]),
            DatabaseDependency::Postgres(runtime),
        );
        let service = build_router(state.unwrap());
        for reader in [
            &mut self.hr,
            &mut self.elsewhere,
            &mut self.payroll,
            &mut self.own,
        ] {
            reader.token = token(&self.w.pool, &keys, reader.org, reader.user, &[]).await;
            reader.service = service.clone();
        }
        self
    }

    async fn updated_at(&self) -> Value {
        let (_, card) = self.hr.call("GET", &self.a1(""), None).await;
        card["employee"]["updated_at"].clone()
    }

    /// The wage and unit now in force, read with the payroll right.
    async fn in_force(&self) -> (Value, Value) {
        let (_, list) = self.payroll.call("GET", &self.a1("/contracts"), None).await;
        let live = (list["items"].as_array().unwrap().iter())
            .find(|row| row["in_force"] == true)
            .unwrap();
        (live["wage_won"].clone(), live["pay_unit"].clone())
    }
}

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
        assert_eq!(row["wage_won"], if open { json!(WON) } else { Value::Null });
        assert_eq!(
            row["pay_unit"],
            if open { json!("MONTHLY") } else { Value::Null }
        );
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
async fn a_request_for_another_pay_is_read_and_decided_with_the_payroll_right(pool: PgPool) {
    let p = paid(pool).await;
    let asked = json!({
        "kind": "PROFILE_CORRECTION", "subject_type": "EMPLOYEE", "subject_id": p.w.a1,
        "payload": { "changes": { "base_pay": 3_300_000, "job": "Settlement" } }, "reason_code": "CORRECTION",
    });
    let request = p.w.ok("POST", "/api/v1/change-requests", asked).await;
    let id = request["id"].as_str().unwrap();
    let list = format!("/api/v1/change-requests?id={id}");
    p.each("GET", &list, None, |page, open| {
        let changes = &page["items"][0]["payload"]["changes"];
        assert_eq!(changes["job"], "Settlement", "the other values stay open");
        assert_eq!(changes["base_pay"].is_null(), !open, "{changes}");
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
}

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
    // A contract for a time before any recorded one states its own pay, so it needs the right.
    let earlier = json!({ "kind": "FIXED_TERM", "start_date": "2024-01-02", "end_date": "2025-01-01",
                          "weekly_minutes": 2400 });
    let (status, out) = p.hr.call("POST", &p.a1("/contracts"), Some(earlier)).await;
    assert_eq!(
        (status, code(&out)),
        (FORBIDDEN, "pay_right_required"),
        "{out}"
    );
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

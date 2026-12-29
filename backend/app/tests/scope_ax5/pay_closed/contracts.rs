// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which wage a contract carries when whoever records it may not see or set one.
use super::*;

fn next(start: &str, end: Option<&str>, weekly_minutes: i64) -> Value {
    let kind = end.map_or("OPEN_ENDED", |_| "FIXED_TERM");
    json!({ "kind": kind, "start_date": start, "end_date": end, "weekly_minutes": weekly_minutes })
}

impl Paid {
    /// The payroll holder puts an end to a1's contract; the wage stays.
    async fn ends(&self, day: &str) {
        let mut body = next("2026-01-02", Some(day), 2400);
        body["supersedes_id"] = json!(self.contract);
        let uri = self.a1("/contracts");
        let (status, out) = self.payroll.call("POST", &uri, Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{out}");
        assert_eq!(out["wage_won"], WON, "{out}");
    }

    async fn records(&self, body: Value) -> Value {
        let (status, out) = self
            .hr
            .call("POST", &self.a1("/contracts"), Some(body))
            .await;
        assert_eq!(status, StatusCode::CREATED, "{out}");
        assert!(!out.to_string().contains("3100000"), "{out}");
        out
    }

    /// The contract as somebody with the payroll right reads it.
    async fn as_payroll(&self, contract: &Value) -> Value {
        let (_, list) = self.payroll.call("GET", &self.a1("/contracts"), None).await;
        (list["items"].as_array().unwrap().iter())
            .find(|row| row["id"] == contract["id"])
            .unwrap()
            .clone()
    }

    async fn wages_to_set(&self, reader: &Ctx) -> Vec<Value> {
        let uri = "/api/v1/me/action-inbox?limit=50";
        let (status, page) = reader.call("GET", uri, None).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        (page["items"].as_array().unwrap().iter())
            .filter(|item| item["kind"] == "contract_pay")
            .cloned()
            .collect()
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_a_running_contract_for_the_same_hours_hands_its_wage_on(pool: PgPool) {
    let p = paid(pool).await;
    p.ends("2026-12-31").await;
    let renewed = p
        .records(next("2027-01-01", Some("2027-12-31"), 2400))
        .await;
    assert_eq!(renewed["pay_withheld"], true, "{renewed}");
    assert_eq!(p.as_payroll(&renewed).await["wage_won"], WON);

    // Half the hours, a gap before the start, and a time before any contract: nobody set those wages.
    for body in [
        next("2028-01-01", Some("2028-12-31"), 1200),
        next("2030-01-01", None, 1200),
        next("2024-01-02", Some("2025-01-01"), 2400),
    ] {
        let made = p.records(body).await;
        assert_eq!(made["pay_undetermined"], true, "{made}");
        assert!(made.get("pay_withheld").is_none(), "{made}");
        let read = p.as_payroll(&made).await;
        assert_eq!(read["pay_undetermined"], true, "{read}");
        assert!(read.get("wage_won").is_none(), "no amount, not 0: {read}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_contract_without_a_wage_waits_for_the_payroll_holder(pool: PgPool) {
    let p = paid(pool).await;
    p.ends("2026-12-31").await;
    let made = p.records(next("2027-01-01", None, 1200)).await;
    assert_eq!(p.wages_to_set(&p.hr).await, Vec::<Value>::new());
    assert_eq!(p.wages_to_set(&p.elsewhere).await, Vec::<Value>::new());
    let line = p.wages_to_set(&p.payroll).await;
    assert_eq!(line.len(), 1, "{line:?}");
    assert_eq!(
        (&line[0]["links"][0]["kind"], &line[0]["links"][0]["id"]),
        (&json!("employee"), &json!(p.w.a1)),
        "{line:?}"
    );

    // HR corrects something else in it: the wage is still open, and the line stays one.
    let mut body = next("2027-01-01", Some("2027-12-31"), 1200);
    body["supersedes_id"] = made["id"].clone();
    let made = p.records(body.clone()).await;
    assert_eq!(made["pay_undetermined"], true, "{made}");
    assert_eq!(p.wages_to_set(&p.payroll).await.len(), 1);

    body["supersedes_id"] = made["id"].clone();
    body["wage_won"] = json!(1_550_000);
    body["pay_unit"] = json!("MONTHLY");
    let uri = p.a1("/contracts");
    let (status, out) = p.payroll.call("POST", &uri, Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{out}");
    assert_eq!(out["wage_won"], 1_550_000);
    assert_eq!(p.wages_to_set(&p.payroll).await, Vec::<Value>::new());
}

/// Nobody is asked to set their own wage, which only a sole administrator may do.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_wage_of_ones_own_contract_waits_for_somebody_else(pool: PgPool) {
    let p = paid(pool).await;
    // The sensitive group below is one of their company.
    let place = json!({ "employee_id": p.w.a2, "legal_entity_id": p.w.le_a, "workplace_id": p.w.wp_a,
                        "valid_from": "2026-01-02" });
    p.w.ok("POST", "/api/v1/employment-assignments", place)
        .await;
    let uri = format!("/api/v1/employees/{}/contracts", p.w.a2);
    let (status, out) =
        p.hr.call("POST", &uri, Some(next("2026-01-02", None, 1200)))
            .await;
    assert_eq!(status, StatusCode::CREATED, "{out}");
    assert_eq!(out["pay_undetermined"], true, "{out}");
    // rls-arming: ok owner links the one staff record to another account.
    let is_a2 = async |reader: &Ctx| {
        sqlx::query("UPDATE users SET employee_id = NULL WHERE employee_id = $1::uuid")
            .bind(&p.w.a2)
            .execute(&p.w.pool)
            .await
            .unwrap();
        sqlx::query("UPDATE users SET employee_id = $2::uuid WHERE id = $1")
            .bind(reader.user.as_uuid())
            .bind(&p.w.a2)
            .execute(&p.w.pool)
            .await
            .unwrap();
    };
    let asked = async |reader: &Ctx| {
        let lines = p.wages_to_set(reader).await;
        lines.first().map(|line| line["links"][0]["kind"].clone())
    };
    let contract = Some(json!("employee"));
    assert_eq!(asked(&p.payroll).await, contract);
    is_a2(&p.payroll).await;
    assert_eq!(asked(&p.payroll).await, None);
    assert_eq!(asked(&p.w.ops).await, contract, "somebody else who may");
    is_a2(&p.w.ops).await;
    assert_eq!(asked(&p.w.ops).await, None);
    assert_eq!(asked(&p.payroll).await, contract);
    // The payroll holder does not reach a sensitive group, and this person may belong to it.
    let right = Some(json!("access_grants"));
    let group = requests::pay_group(&p.w, "Executives", Some(true)).await;
    assert_eq!(asked(&p.payroll).await, None);
    assert_eq!(asked(&p.w.ops).await, right, "nobody else may set it");
    // rls-arming: ok owner opens the synthetic pay group again.
    sqlx::query("UPDATE pay_groups SET sensitive = false WHERE id = $1")
        .bind(group)
        .execute(&p.w.pool)
        .await
        .unwrap();
    assert_eq!(asked(&p.payroll).await, contract);
    // rls-arming: ok owner ends every payroll grant.
    sqlx::query(
        "UPDATE access_grants g SET valid_to = now() - interval '1 second' \
          WHERE g.org_id = $1 AND EXISTS (SELECT 1 FROM access_role_lines l \
                WHERE l.org_id = g.org_id AND l.role_id = g.role_id AND l.domain = 'pay')",
    )
    .bind(p.w.org)
    .execute(&p.w.pool)
    .await
    .unwrap();
    assert_eq!(asked(&p.payroll).await, None);
    assert_eq!(
        asked(&p.w.ops).await,
        right,
        "nobody may: the right is given first"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn whoever_sees_the_pay_without_changing_it_corrects_the_rest_of_the_contract(pool: PgPool) {
    let mut p = paid(pool).await;
    let lines = json!([{ "domain": "hr_basic", "levels": ["edit"] }, { "domain": "pay", "levels": ["view"] }]);
    let role = p.w.role("HR records and pay view", lines).await;
    let reader = account(&mut p.w, &[(&role, "TENANT", None)]).await;
    let uri = p.a1("/contracts");
    let (_, list) = reader.call("GET", &uri, None).await;
    assert_eq!(list["items"][0]["wage_won"], WON, "{list}");
    assert_eq!(list["pay_editable"], false, "{list}");
    assert_eq!(
        p.payroll.call("GET", &uri, None).await.1["pay_editable"],
        true
    );

    let correction = |of: &Value, won: Option<i64>| {
        let mut body = next("2026-01-02", None, 2400);
        body["supersedes_id"] = of.clone();
        if let Some(won) = won {
            (body["wage_won"], body["pay_unit"]) = (json!(won), json!("MONTHLY"));
        }
        Some(body)
    };
    let recorded = json!(p.contract);
    let (status, out) = (reader.call("POST", &uri, correction(&recorded, Some(WON + 1)))).await;
    assert_eq!((status, code(&out)), (FORBIDDEN, "pay_right_required"));
    // The amount on the page may be sent back, or left out.
    let (status, out) = (reader.call("POST", &uri, correction(&recorded, Some(WON)))).await;
    assert_eq!(status, StatusCode::CREATED, "{out}");
    let (status, out) = (reader.call("POST", &uri, correction(&out["id"], None))).await;
    assert_eq!(status, StatusCode::CREATED, "{out}");
    assert_eq!(out["wage_won"], WON, "{out}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_first_contract_goes_with_the_pay_of_the_profile(pool: PgPool) {
    let p = paid(pool).await;
    let uri = format!("/api/v1/employees/{}/contracts", p.w.a2);
    let won: i64 = sqlx::query_scalar(
        "UPDATE employee_employment_profiles SET base_pay = 2750000, base_pay_won = 2750000, pay_unit = 'MONTHLY' \
          WHERE employee_id = $1::uuid AND NOT EXISTS (SELECT 1 FROM employee_contracts WHERE employee_id = $1::uuid) \
         RETURNING base_pay_won",
    )
    .bind(&p.w.a2)
    .fetch_one(&p.w.pool)
    .await
    .unwrap();
    let (_, list) = p.hr.call("GET", &uri, None).await;
    assert_eq!(
        (&list["items"], &list["pay_editable"]),
        (&json!([]), &json!(false))
    );
    let body = next("2026-01-02", None, 2400);
    let (status, out) = p.hr.call("POST", &uri, Some(body)).await;
    assert_eq!(status, StatusCode::CREATED, "{out}");
    assert_eq!(out["pay_withheld"], true, "{out}");
    let (_, list) = p.payroll.call("GET", &uri, None).await;
    assert_eq!(list["items"][0]["wage_won"], won, "{list}");
}

/// Somebody who comes back is not paid what they earned before, unless a payroll holder says so.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_pay_of_an_ended_employment_is_not_taken_up_again(pool: PgPool) {
    let p = paid(pool).await;
    p.ends("2026-06-30").await;
    let day =
        (console_hr_adapter_postgres::clock::today_kst() + time::Duration::days(7)).to_string();
    for untyped in [false, true] {
        let person = if untyped { &p.w.a2 } else { &p.w.a1 };
        sqlx::query(
            "WITH gone AS (UPDATE employees SET employment_status = 'EXITED', exit_date = hire_date \
                            WHERE id = $1::uuid), \
                  left_place AS (UPDATE employment_assignments SET valid_to = valid_from + 1 \
                            WHERE employee_id = $1::uuid AND valid_to IS NULL) \
             UPDATE employee_employment_profiles SET base_pay = 2750000, base_pay_won = 2750000, pay_unit = 'MONTHLY', \
                    employment_type = CASE WHEN $2 THEN NULL ELSE employment_type END \
              WHERE employee_id = $1::uuid",
        )
        .bind(person)
        .bind(untyped)
        .execute(&p.w.pool)
        .await
        .unwrap();
        let uri = format!("/api/v1/employees/{person}/rehire");
        let back = |pay: Option<i64>| {
            let mut body = json!({ "hire_date": day, "employment_type": "REGULAR", "phone": "010-1234-0000",
                                   "org_unit_id": p.w.dept_x, "position": "Clerk", "idempotency_key": Uuid::new_v4() });
            if let Some(won) = pay {
                (body["base_pay_won"], body["pay_unit"]) = (json!(won), json!("MONTHLY"));
            }
            Some(body)
        };
        let card = format!("/api/v1/employees/{person}");
        for (reader, may) in [(&p.hr, false), (&p.payroll, true)] {
            let (_, card) = reader.call("GET", &card, None).await;
            assert_eq!(card["pay_editable"], may, "the form asks for a pay: {card}");
        }
        if untyped {
            // Right or wrong, a stated amount gets the same answer.
            for won in [2_750_000, 2_900_000] {
                let (status, out) = p.hr.call("POST", &uri, back(Some(won))).await;
                assert_eq!(
                    (status, code(&out)),
                    (FORBIDDEN, "pay_right_required"),
                    "{out}"
                );
            }
        }
        let (status, out) = p.hr.call("POST", &uri, back(None)).await;
        assert!(status.is_success(), "{out}");
        assert!(!out.to_string().contains("2750000"), "{out}");
        let uri = format!("/api/v1/employees/{person}/contracts");
        let body = next(&day, None, 1200);
        let (status, out) = p.hr.call("POST", &uri, Some(body)).await;
        assert_eq!(status, StatusCode::CREATED, "{out}");
        assert_eq!(out["pay_undetermined"], true, "{out}");
    }
}

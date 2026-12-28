// SPDX-License-Identifier: LicenseRef-Proprietary
//! The answer of an earlier command is kept: read again, it names a pay only to somebody who may read it now,
//! and it never says whether a guess is right.
use super::*;
use axum::body::{Body, to_bytes};
use http::{Request, header};
use tower::ServiceExt;

impl Paid {
    /// An answer as a server that still showed the pay to everybody kept it, in this account's name.
    async fn keeps(&self, by: &Ctx, command: &str, touched: &str, result: &Value) -> String {
        // rls-arming: ok owner stages an answer of an earlier release.
        sqlx::query_scalar(
            "INSERT INTO command_outcomes (org_id, actor_id, idempotency_key, command, request_fingerprint, state, \
                                           result, touched, settled_at) \
             VALUES ($1, $2, gen_random_uuid()::text, $3, repeat('a', 64), 'APPLIED', $4, $5, now()) \
             RETURNING idempotency_key",
        )
        .bind(self.w.org)
        .bind(by.user.as_uuid())
        .bind(command)
        .bind(result)
        .bind(json!([{ "type": touched, "id": self.w.a1 }]))
        .fetch_one(&self.w.pool)
        .await
        .unwrap()
    }
}

/// Both reads of a kept answer.
async fn read_again(reader: &Ctx, key: &str) -> [Value; 2] {
    let (status, one) = (reader.call("GET", &format!("/api/v1/requests/{key}"), None)).await;
    assert_eq!(status, StatusCode::OK, "{one}");
    let (status, all) = reader.call("GET", "/api/v1/me/requests", None).await;
    assert_eq!(status, StatusCode::OK, "{all}");
    let mine = (all["items"].as_array().unwrap().iter())
        .find(|item| item["idempotency_key"] == key || item["id"] == one["id"])
        .unwrap_or_else(|| panic!("the answer is listed: {all}"));
    [one["result"].clone(), mine["result"].clone()]
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_answer_kept_from_before_names_the_pay_only_to_whoever_may_read_it_now(pool: PgPool) {
    let p = paid(pool).await;
    let contract =
        json!({ "id": p.contract, "wage_won": WON, "pay_unit": "MONTHLY", "weekly_minutes": 2400 });
    let command = "POST /api/v1/employees/{id}/contracts";
    for (reader, open) in [
        (&p.hr, false),
        (&p.elsewhere, false),
        (&p.payroll, true),
        (&p.own, true),
    ] {
        let key = p.keeps(reader, command, "employee", &contract).await;
        for result in read_again(reader, &key).await {
            assert_eq!(
                result["weekly_minutes"], 2400,
                "the rest is served: {result}"
            );
            assert_eq!(result.get("wage_won").is_some(), open, "{result}");
            assert_eq!(result.get("pay_unit").is_some(), open, "{result}");
        }
    }

    // The payroll holder's own command, read again after the right has gone.
    let mut body = json!({ "kind": "OPEN_ENDED", "start_date": "2026-01-02", "wage_won": 3_200_000,
                           "pay_unit": "MONTHLY", "weekly_minutes": 2400 });
    body["supersedes_id"] = json!(p.contract);
    let uri = p.a1("/contracts");
    let (status, made) = p.payroll.call("POST", &uri, Some(body.clone())).await;
    assert_eq!(
        (status, &made["wage_won"]),
        (StatusCode::CREATED, &json!(3_200_000))
    );
    let key = p.payroll.key.get();
    assert_eq!(
        read_again(&p.payroll, &key.to_string()).await[0]["wage_won"],
        3_200_000
    );
    // rls-arming: ok owner ends the payroll grant; the staff record grant stays.
    sqlx::query(
        "UPDATE access_grants g SET valid_to = now() - interval '1 second' \
          WHERE g.account_id = $1 AND EXISTS (SELECT 1 FROM access_role_lines l \
                WHERE l.org_id = g.org_id AND l.role_id = g.role_id AND l.domain = 'pay')",
    )
    .bind(p.payroll.user.as_uuid())
    .execute(&p.w.pool)
    .await
    .unwrap();
    p.payroll.key.set(key);
    let (_, replayed) = p.payroll.retry("POST", &uri, Some(body)).await;
    p.payroll.key.set(key);
    let [one, mine] = read_again(&p.payroll, &key.to_string()).await;
    for answer in [replayed, one, mine] {
        assert!(!answer.to_string().contains("3200000"), "{answer}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_guess_under_the_key_of_the_recorded_contract_is_not_answered(pool: PgPool) {
    let p = paid(pool).await;
    let uri = p.a1("/contracts");
    // The first account records two contracts without seeing their wage. The keys are known to it, and may
    // be to others: one is tried with the right amount, the other with a wrong one.
    let (mut before, mut tried) = (p.contract.clone(), Vec::new());
    for guess in [WON, 2_900_000] {
        let mut body = json!({ "kind": "OPEN_ENDED", "start_date": "2026-01-02", "weekly_minutes": 2400,
                               "supersedes_id": before });
        let (status, out) = p.hr.call("POST", &uri, Some(body.clone())).await;
        assert_eq!(status, StatusCode::CREATED, "{out}");
        out["id"].as_str().unwrap().clone_into(&mut before);
        (body["wage_won"], body["pay_unit"]) = (json!(guess), json!("MONTHLY"));
        tried.push((p.hr.key.get(), body));
    }
    let spellings: [fn(Uuid) -> String; 5] = [
        |key| key.to_string(),
        |key| key.to_string().to_uppercase(),
        |key| key.simple().to_string(),
        |key| key.braced().to_string(),
        |key| key.urn().to_string(),
    ];
    for spelt in spellings {
        for reader in [&p.hr, &p.elsewhere] {
            let mut answers = Vec::new();
            for (key, body) in &tried {
                let spelling = spelt(*key);
                let request = Request::post(&uri)
                    .header(header::AUTHORIZATION, format!("Bearer {}", reader.token))
                    .header(header::CONTENT_TYPE, "application/json")
                    .header("Idempotency-Key", &spelling)
                    .body(Body::from(body.to_string()));
                let response = reader
                    .service
                    .clone()
                    .oneshot(request.unwrap())
                    .await
                    .unwrap();
                let status = response.status();
                assert!(status.is_client_error(), "{spelling}: {status}");
                let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
                let out: Value = serde_json::from_slice(&bytes).unwrap();
                answers.push((status, code(&out).to_owned()));
            }
            assert_eq!(answers[0], answers[1], "right and wrong alike");
        }
    }
}

/// A returned run of the group with one line for the person.
async fn returned_run(p: &Paid, group: Uuid) -> Uuid {
    // rls-arming: ok owner stages a synthetic run that an approver sent back.
    sqlx::query_scalar(
        "WITH run AS (INSERT INTO payroll_draft_runs (org_id, pay_group_id, kind, attribution_month, pay_date, period_start, \
             period_end, variable_period_start, variable_period_end, source_label, status, submitted_by) \
           VALUES ($1, $2, 'REGULAR', '2026-10-01', '2026-10-30', '2026-10-01', '2026-10-31', '2026-10-01', '2026-10-31', \
                   'October', 'REJECTED', $4) RETURNING org_id, id), \
         line AS (INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, employee_display_name, \
             employee_company, calculation_status) \
           SELECT org_id, id, $3::uuid, 'one', 'Employee one', 'Synthetic Co.', 'READY_FOR_REVIEW' FROM run \
           RETURNING org_id, run_id, id) \
         INSERT INTO payroll_line_calculations (org_id, run_id, line_id, version, gross_won, base_pay_won, deductions, \
             total_deductions_won, net_won, tax_table_version) \
         SELECT org_id, run_id, id, 1, $5, $5, '[]', 0, $5, 'fixture' FROM line RETURNING run_id",
    )
    .bind(p.w.org)
    .bind(group)
    .bind(&p.w.a1)
    .bind(p.payroll.user.as_uuid())
    .bind(WON)
    .fetch_one(&p.w.pool)
    .await
    .unwrap()
}

/// A repeated command of a payroll run says that it was applied and answers with no figures, whoever asks.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_repeated_payroll_command_names_no_pay(pool: PgPool) {
    let p = paid(pool).await;
    let group = requests::pay_group(&p.w, "Everyone", Some(false)).await;
    let uri = format!(
        "/api/v1/payroll/runs/{}/withdraw",
        returned_run(&p, group).await
    );
    let (status, first) = p.payroll.call("POST", &uri, None).await;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(first["lines"][0]["base_pay_won"], WON, "{first}");
    let (status, again) = p.payroll.retry("POST", &uri, None).await;
    assert_eq!(
        (status, code(&again)),
        (StatusCode::CONFLICT, "command_applied")
    );
    assert!(!again.to_string().contains("3100000"), "{again}");
}

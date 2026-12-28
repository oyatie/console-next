// SPDX-License-Identifier: LicenseRef-Proprietary
//! Why somebody left is for whoever has a part in it. An account that may open the staff list and
//! nothing more reads the date of the exit; the reason, the words written with it and the steps that
//! give it away reach it by no way.
use super::*;

const NOTE: &str = "left after a quarrel with the shift lead";
const CODE: &str = "WORKING_CONDITIONS";
/// The step only a resignation has.
const STEP: &str = "RS1";

/// Every read an exit travels by, as `ctx` gets it.
async fn reads(ctx: &Ctx, employee: &str, case: &str) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for uri in [
        "/api/v1/hr/exit-cases".to_owned(),
        format!("/api/v1/hr/exit-cases/{case}"),
        "/api/v1/hr/absence-exit-dashboard".to_owned(),
        format!("/api/v1/employees/{employee}/lifecycle-events"),
        format!("/api/v1/employees/{employee}/lifecycle-cases"),
        format!("/api/v1/lifecycle-cases/{case}"),
        "/api/v1/employees".to_owned(),
        format!("/api/v1/employees/{employee}"),
    ] {
        let (status, body) = ctx.call("GET", &uri, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}: {body}");
        out.push((uri, body));
    }
    out
}

/// The reads whose answer holds `word`.
fn telling<'a>(reads: &'a [(String, Value)], word: &str) -> Vec<&'a str> {
    reads
        .iter()
        .filter(|(_, body)| body.to_string().contains(word))
        .map(|(uri, _)| uri.as_str())
        .collect()
}

/// Turns the recorded event into one its date refused, and back: the table takes no such edit itself.
async fn refuse_on_its_date(pool: &PgPool, event: &Value, refused: bool) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE employee_lifecycle_events SET \
         state = CASE WHEN $2 THEN 'APPLY_FAILED' ELSE 'APPLIED' END, \
         failure_code = CASE WHEN $2 THEN 'exit_protected_period' END, \
         failure_reason = CASE WHEN $2 THEN 'blocked' END WHERE id = $1::text::uuid",
    )
    .bind(event.as_str().unwrap())
    .bind(refused)
    .execute(tx.as_mut())
    .await
    .unwrap();
    // Somebody whose exit was refused is still employed, and the staff list names the refused act.
    sqlx::query(
        "UPDATE employees SET employment_status = CASE WHEN $2 THEN 'ACTIVE' ELSE 'EXITED' END \
         WHERE id = (SELECT employee_id FROM employee_lifecycle_events WHERE id = $1::text::uuid)",
    )
    .bind(event.as_str().unwrap())
    .bind(refused)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_reason_for_leaving_reaches_only_who_has_a_part_in_the_exit(pool: PgPool) {
    let mut w =
        world::world_with_lines(pool, json!([{ "domain": "hr_basic", "levels": ["view"] }])).await;
    let (a1, wp_a) = (w.a1.clone(), w.wp_a.clone());
    let exit = json!({ "employee_id": a1, "effective_exit_date": support::today_kst(),
                       "site_manager_note": NOTE, "exit_reason_code": CODE });
    let case = w.ok("POST", "/api/v1/hr/exit-cases", exit).await;
    let id = case["id"].as_str().unwrap().to_owned();
    let acks = json!({ "privacy_notice_ack": true, "korean_labor_law_ack": true,
                       "payroll_cutoff_ack": true, "retirement_settlement_ack": true });
    w.ok(
        "POST",
        &format!("/api/v1/hr/exit-cases/{id}/confirm"),
        json!({ "signoffs": acks }),
    )
    .await;

    let history = format!("/api/v1/employees/{a1}/lifecycle-events");
    let (_, history) = w.ops.call("GET", &history, None).await;
    let event = history["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["event_type"] == "TERMINATE")
        .unwrap()["id"]
        .clone();
    let order = json!({ "title": "Personnel order", "notice_date": support::today_kst(),
                        "event_ids": [&event] });
    let order = w.ok("POST", "/api/v1/appointment-notices", order).await;
    let order = format!(
        "/api/v1/appointment-notices/{}",
        order["id"].as_str().unwrap()
    );

    // A colleague who may open the staff list of the place.
    let colleague = w.holder("WORKPLACE", Some(&wp_a)).await;
    let seen = reads(&colleague, &a1, &id).await;
    for word in [NOTE, CODE, STEP] {
        assert_eq!(telling(&seen, word), Vec::<&str>::new(), "{word}");
    }
    let read = &seen[1].1;
    assert_eq!(read["reason_withheld"], true, "{read}");
    assert_eq!(read["effective_exit_date"], support::today_kst());
    let ended = seen[3].1["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|event| event["event_type"] == "TERMINATE")
        .unwrap_or_else(|| panic!("no exit in {}", seen[3].1));
    assert_eq!(ended["reason_withheld"], true);

    let (status, announced) = colleague.call("GET", &order, None).await;
    assert_eq!(status, StatusCode::OK, "{announced}");
    assert!(!announced.to_string().contains(NOTE), "{announced}");
    let (_, issued) = w.ops.call("GET", &order, None).await;
    assert!(issued.to_string().contains(NOTE), "{issued}");

    // Only a dismissal can be refused on its date, so the refusal tells the reason as well.
    refuse_on_its_date(&w.pool, &event, true).await;
    let history = format!("/api/v1/employees/{a1}/lifecycle-events");
    for (ctx, told) in [(&colleague, false), (&w.ops, true)] {
        let (_, body) = ctx.call("GET", &history, None).await;
        assert!(body.to_string().contains("APPLY_FAILED"), "{body}");
        assert_eq!(body.to_string().contains("exit_protected_period"), told);
        let card = format!("/api/v1/employees/{a1}");
        for uri in ["/api/v1/employees?lifecycle_apply_failed=true", &card] {
            let (_, body) = ctx.call("GET", uri, None).await;
            let body = body.to_string();
            assert!(body.contains("exit_not_applied"), "{uri}: {body}");
            assert!(!body.contains("exit_protected_period"), "{uri}: {body}");
        }
    }
    refuse_on_its_date(&w.pool, &event, false).await;

    // Whoever also records the exits of the place, and the one who recorded this one.
    let role = w
        .role(
            "Exits",
            json!([{ "domain": "hr_basic", "levels": ["view"] }, { "domain": "exit", "levels": ["edit"] }]),
        )
        .await;
    let user = support::add_user(&w.pool, w.org, &[]).await;
    w.grant(user, &role, "WORKPLACE", Some(&wp_a)).await;
    let site = support::ctx(&w.pool, w.org, user, &[], None).await;
    for (who, ctx) in [("exits of the place", &site), ("ops", &w.ops)] {
        let seen = reads(ctx, &a1, &id).await;
        for (word, answers) in [(NOTE, 4), (CODE, 3), (STEP, 2), ("reason_withheld", 0)] {
            let telling = telling(&seen, word);
            assert_eq!(telling.len(), answers, "{who}, {word}: {telling:?}");
        }
    }
}

/// Nobody is shown the reason of their own exit: whoever confirms it leaves standing what was reported.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_reason_nobody_was_shown_is_not_replaced(pool: PgPool) {
    let lines = json!([{ "domain": "hr_basic", "levels": ["view"] }, { "domain": "exit", "levels": ["edit"] }]);
    let mut w = world::world_with_lines(pool, lines).await;
    let (a1, dept) = (w.a1.clone(), w.dept_x.clone());
    let exit = json!({ "employee_id": a1, "effective_exit_date": support::today_kst(),
                       "site_manager_note": NOTE, "exit_reason_code": CODE });
    let case = w.ok("POST", "/api/v1/hr/exit-cases", exit).await;
    let confirm = format!(
        "/api/v1/hr/exit-cases/{}/confirm",
        case["id"].as_str().unwrap()
    );
    let leaver = w.holder("DEPARTMENT", Some(&dept)).await;
    sqlx::query("UPDATE users SET employee_id = $2::uuid WHERE id = $1")
        .bind(leaver.user.as_uuid())
        .bind(&a1)
        .execute(&w.pool)
        .await
        .unwrap();
    let acks = json!({ "privacy_notice_ack": true, "korean_labor_law_ack": true,
                       "payroll_cutoff_ack": true, "retirement_settlement_ack": true });

    // Not the reported one either: whoever may not read it does not find it by trying.
    for reason in ["PERSONAL", CODE] {
        let named = json!({ "signoffs": &acks, "exit_reason_code": reason });
        let (status, body) = leaver.call("POST", &confirm, Some(named)).await;
        assert_eq!(
            (status, body["error"]["code"].as_str()),
            (StatusCode::CONFLICT, Some("exit_reason_reported")),
            "{body}"
        );
    }
    let (status, body) = leaver
        .call("POST", &confirm, Some(json!({ "signoffs": acks })))
        .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(body["reason_withheld"], true);
    let kept = confirm.replace("/confirm", "");
    let (_, kept) = w.ops.call("GET", &kept, None).await;
    assert_eq!(kept["exit_reason_code"], CODE);
}

/// Nobody has recorded a reason: whoever confirms is told so, shown reasons or not, and brings one.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exit_reported_without_a_reason_asks_whoever_confirms(pool: PgPool) {
    let lines = json!([{ "domain": "hr_basic", "levels": ["view"] }, { "domain": "exit", "levels": ["edit"] }]);
    let mut w = world::world_with_lines(pool, lines).await;
    let (a1, dept) = (w.a1.clone(), w.dept_x.clone());
    let exit = json!({ "employee_id": a1, "effective_exit_date": support::today_kst(), "site_manager_note": NOTE });
    let case = w.ok("POST", "/api/v1/hr/exit-cases", exit).await;
    let uri = format!("/api/v1/hr/exit-cases/{}", case["id"].as_str().unwrap());
    let confirm = format!("{uri}/confirm");
    let head = w.holder("DEPARTMENT", Some(&dept)).await;

    let (_, read) = head.call("GET", &uri, None).await;
    assert!(read["exit_reason_code"].is_null(), "{read}");
    assert_eq!(read["reason_withheld"], read["reason_missing"], "{read}");

    let mut body = json!({ "signoffs": { "privacy_notice_ack": true, "korean_labor_law_ack": true,
                           "payroll_cutoff_ack": true, "retirement_settlement_ack": true } });
    let (status, refused) = head.call("POST", &confirm, Some(body.clone())).await;
    assert_eq!(
        (status, refused["error"]["code"].as_str()),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Some("exit_reason_required")
        ),
        "{refused}"
    );
    body["exit_reason_code"] = json!(CODE);
    let (status, confirmed) = head.call("POST", &confirm, Some(body)).await;
    assert_eq!(status, StatusCode::OK, "{confirmed}");
    let (_, kept) = w.ops.call("GET", &uri, None).await;
    assert_eq!(kept["exit_reason_code"], CODE);
}

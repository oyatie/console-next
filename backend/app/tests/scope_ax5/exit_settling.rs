// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who settles an exit: a right from a workplace upwards, never the leader of a department, and on
//! one's own exit only the sole administrator. And what a case and the register still tell afterwards.
use super::exit_doors::{CODE, NOTE, leaving, read};
use super::names::holding;
use super::*;

/// The step `key` of a case, as its reader may take it.
fn may(case: &Value, key: &str) -> Option<bool> {
    let steps = case["next_actions"].as_array().unwrap();
    let step = steps.iter().find(|step| step["key"] == key);
    step.unwrap_or_else(|| panic!("no {key} in {case}"))["may"].as_bool()
}

async fn settle_offered(ctx: &Ctx) -> bool {
    let inbox = read(ctx, "/api/v1/me/action-inbox?limit=100").await;
    let items = inbox["items"].as_array().unwrap();
    items.iter().any(|item| item["kind"] == "hr_exit_settle")
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_handles_exits_and_does_not_settle_them(pool: PgPool) {
    let mut l = leaving(pool).await;
    let uri = format!("/api/v1/hr/exit-cases/{}", l.case);
    let (confirm, draft) = (format!("{uri}/confirm"), format!("{uri}/approval-draft"));
    let (dept, wp) = (l.w.dept_x.clone(), l.w.wp_a.clone());
    let lines = |level, kind, node| {
        [
            ("hr_basic", "view", "TENANT", None),
            ("exit", level, kind, Some(node)),
        ]
    };
    // Figures sent along with the confirmation are figures too.
    let approver = holding(&mut l.w, &lines("approve", "DEPARTMENT", dept.as_str())).await;
    let mut hq = json!({ "hq_confirmation": true, "settlement_input": {
        "average_wage_period_start": "2026-07-01", "average_wage_period_end": "2026-09-30",
        "average_wage_calendar_days": 92, "average_wage_total_won": 9_200_000,
        "monthly_ordinary_wage_won": 3_000_000 } });
    let pool = l.w.pool.clone();
    let (method, body) = ("POST", Some(hq.clone()));
    refused(
        &pool,
        &approver,
        method,
        &confirm,
        body,
        FORBIDDEN,
        "out_of_scope",
    )
    .await;
    hq["settlement_input"].take();
    let (status, done) = approver.call(method, &confirm, Some(hq)).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    l.settled().await;

    let leader = holding(&mut l.w, &lines("edit", "DEPARTMENT", dept.as_str())).await;
    let case = read(&leader, &uri).await;
    assert_eq!(may(&case, "prepare_settlement"), Some(false), "{case}");
    assert_eq!(may(&case, "reject_exit"), Some(true), "{case}");
    assert!(!settle_offered(&leader).await);
    let plan = json!({ "kind": "FINAL_PAY", "planned_pay_date": support::today_kst() });
    let date = format!("{uri}/payment-date");
    for (method, to, body) in [("POST", &draft, json!({})), ("PUT", &date, plan)] {
        let code = "out_of_scope";
        refused(&pool, &leader, method, to, Some(body), FORBIDDEN, code).await;
    }

    let site = holding(&mut l.w, &lines("edit", "WORKPLACE", wp.as_str())).await;
    assert_eq!(
        may(&read(&site, &uri).await, "prepare_settlement"),
        Some(true)
    );
    assert!(settle_offered(&site).await);
    let (status, drafted) = site.call(method, &draft, Some(json!({}))).await;
    assert_eq!(status, StatusCode::OK, "{drafted}");
}

/// A company's only administrator files their own settlement: they see the figures and never the words,
/// and the act is marked for review. With a second holder it is that person's work.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_only_administrator_settles_their_own_exit(pool: PgPool) {
    let mut l = leaving(pool).await;
    let uri = format!("/api/v1/hr/exit-cases/{}", l.case);
    let draft = format!("{uri}/approval-draft");
    let lines = [
        ("hr_basic", "view", "TENANT", None),
        ("exit", "approve", "TENANT", None),
    ];
    let approver = holding(&mut l.w, &lines).await;
    let hq = Some(json!({ "hq_confirmation": true }));
    let confirm = format!("{uri}/confirm");
    let (status, done) = approver.call("POST", &confirm, hq).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    l.settled().await;
    let ops = l.w.ops.user;
    // One account to a person: the leaver's own is let go, and nobody else keeps a right.
    for sql in [
        "UPDATE users SET employee_id = NULL WHERE org_id = $1 AND id <> $2",
        "UPDATE users SET employee_id = $3::uuid WHERE org_id = $1 AND id = $2",
    ] {
        let query = sqlx::query(sql).bind(l.w.org).bind(ops.as_uuid());
        let query = if sql.contains("$3") {
            query.bind(&l.w.a1)
        } else {
            query
        };
        query.execute(&l.w.pool).await.unwrap();
    }
    // Somebody else handles exits of the whole company.
    let case = read(&l.w.ops, &uri).await;
    assert_eq!(may(&case, "prepare_settlement"), Some(false), "{case}");
    assert_eq!(
        case["settlement_package"]["figures_withheld"], true,
        "{case}"
    );
    let pool = l.w.pool.clone();
    let body = Some(json!({}));
    refused(
        &pool,
        &l.w.ops,
        "POST",
        &draft,
        body,
        FORBIDDEN,
        "own_record_forbidden",
    )
    .await;

    sqlx::query("UPDATE users SET is_active = false WHERE org_id = $1 AND id <> $2")
        .bind(l.w.org)
        .bind(ops.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let case = read(&l.w.ops, &uri).await;
    assert_eq!(may(&case, "prepare_settlement"), Some(true), "{case}");
    assert_eq!(
        case["settlement_package"]["severance_pay_won"], 9_000_000,
        "{case}"
    );
    let filed = l.w.ok("POST", &draft, json!({})).await;
    for told in [&case, &filed] {
        assert_eq!(told["reason_withheld"], true, "{told}");
        assert!(!told.to_string().contains(NOTE), "{told}");
    }
    let marked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'authz.own_record.break_glass' \
         AND after_snap->>'feature' = 'exit_settlement_manage' AND (after_snap->>'review_required')::bool",
    )
    .bind(l.w.org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(marked, 1);
}

/// A company keeps reading the case it recorded after the person went on to another one.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_case_stays_readable_where_it_was_recorded(pool: PgPool) {
    let mut w = world(pool).await;
    let exit = json!({ "employee_id": w.a1, "effective_exit_date": "2027-03-31",
                       "site_manager_note": NOTE, "exit_reason_code": CODE });
    let case = w.ok("POST", "/api/v1/hr/exit-cases", exit).await;
    let uri = format!("/api/v1/hr/exit-cases/{}", case["id"].as_str().unwrap());
    let reason = json!({ "reason": "The person stays" });
    w.ok("POST", &format!("{uri}/cancel"), reason).await;
    // The place changes past the guards of the tables: only what is read afterwards is asked here.
    let mut tx = w.pool.begin().await.unwrap();
    for sql in [
        "SET LOCAL session_replication_role = replica",
        "UPDATE employment_assignments a SET legal_entity_id = b.legal_entity_id, \
             workplace_id = b.workplace_id FROM employment_assignments b \
         WHERE a.employee_id = $1::uuid AND b.employee_id = $2::uuid",
        "UPDATE employees a SET org_unit_id = b.org_unit_id, home_branch_id = b.home_branch_id \
         FROM employees b WHERE a.id = $1::uuid AND b.id = $2::uuid",
    ] {
        let mut query = sqlx::query(sql);
        if sql.contains("$1") {
            query = query.bind(&w.a1).bind(&w.b1);
        }
        query.execute(tx.as_mut()).await.unwrap();
    }
    tx.commit().await.unwrap();

    let nodes = [
        ("LEGAL_ENTITY", w.le_a.clone(), true),
        ("WORKPLACE", w.wp_a.clone(), true),
        ("DEPARTMENT", w.dept_x.clone(), false),
        ("LEGAL_ENTITY", w.le_b.clone(), true),
    ];
    for (kind, node, opens) in nodes {
        let ctx = holding(&mut w, &[("exit", "edit", kind, Some(node.as_str()))]).await;
        let list = read(&ctx, "/api/v1/hr/exit-cases").await;
        assert_eq!(list["total"], i64::from(opens), "{kind}: {list}");
        assert_eq!(list.to_string().contains(NOTE), opens, "{kind}: {list}");
        let (status, one) = ctx.call("GET", &uri, None).await;
        assert_eq!(status == StatusCode::OK, opens, "{kind}: {one}");
        assert_eq!(one["exit_reason_code"] == CODE, opens, "{kind}: {one}");
    }
}

/// The register items of a leaver who keeps the HR records say that a reason is on file, not which.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nobody_reads_their_own_reason_among_the_register_items(pool: PgPool) {
    let l = leaving(pool).await;
    // The register tells the reason of the exit on record, not of one still ahead.
    sqlx::query(
        "UPDATE employees e SET exit_date = c.effective_exit_date::text FROM employee_exit_cases c \
          WHERE c.org_id = e.org_id AND c.employee_id = e.id AND e.id = $1::uuid",
    )
    .bind(&l.w.a1)
    .execute(&l.w.pool)
    .await
    .unwrap();
    let one = format!("/api/v1/employees/{}/register-facts", l.w.a1);
    let batch = json!({ "ids": [&l.w.a1] });
    for (ctx, told) in [(&l.keeper, true), (&l.leaver, false)] {
        let path = "/api/v1/employees/register-facts/query";
        let (status, page) = ctx.call("POST", path, Some(batch.clone())).await;
        assert_eq!(status, StatusCode::OK, "{page}");
        for facts in [&read(ctx, &one).await, &page["items"][0]] {
            assert_eq!(facts["exit_reason_code"] == CODE, told, "{facts}");
            assert_eq!(facts["exit_reason_label"].is_string(), told, "{facts}");
            assert_eq!(facts["exit_reason_withheld"] == true, !told, "{facts}");
        }
    }
}

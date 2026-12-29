// SPDX-License-Identifier: LicenseRef-Proprietary
//! What an exit tells, one test for each door it travels by. Whoever keeps the HR record reads the
//! reason, because the statutory register states it, and not the words written about it; whoever
//! handles the exit reads both; the leaver reads neither, whatever rights they hold.
use super::names::holding;
use super::*;

pub(super) const NOTE: &str = "left after a quarrel with the shift lead";
pub(super) const CODE: &str = "WORKING_CONDITIONS";
/// The step only a resignation has.
const STEP: &str = "RS1";

/// A confirmed exit that takes effect later, so that the leaver still has their account.
pub(super) struct Leaving {
    pub(super) w: World,
    pub(super) case: String,
    event: String,
    pub(super) keeper: Ctx,
    handler: Ctx,
    viewer: Ctx,
    pub(super) leaver: Ctx,
}

pub(super) async fn leaving(pool: PgPool) -> Leaving {
    let mut w = world::world(pool).await;
    let a1 = w.a1.clone();
    let last_day = (time::OffsetDateTime::now_utc() + time::Duration::days(20)).date();
    let exit = json!({ "employee_id": a1, "effective_exit_date": last_day.to_string(),
                       "site_manager_note": NOTE, "exit_reason_code": CODE });
    let case = w.ok("POST", "/api/v1/hr/exit-cases", exit).await;
    let case = case["id"].as_str().unwrap().to_owned();
    let acks = json!({ "privacy_notice_ack": true, "korean_labor_law_ack": true,
                       "payroll_cutoff_ack": true, "retirement_settlement_ack": true });
    let confirm = format!("/api/v1/hr/exit-cases/{case}/confirm");
    let out = w.ok("POST", &confirm, json!({ "signoffs": acks })).await;
    let event = out["exit_lifecycle_event_id"].as_str().unwrap().to_owned();
    let records = |level| ("hr_basic", level, "TENANT", None);
    let exits = |level| ("exit", level, "TENANT", None);
    let keeper = holding(&mut w, &[records("view"), records("edit")]).await;
    let handler = holding(&mut w, &[records("view"), exits("edit")]).await;
    let viewer = holding(&mut w, &[records("view"), exits("view")]).await;
    let every = [
        records("view"),
        records("edit"),
        exits("view"),
        exits("edit"),
    ];
    let leaver = holding(&mut w, &every).await;
    sqlx::query("UPDATE users SET employee_id = $2::uuid WHERE id = $1")
        .bind(leaver.user.as_uuid())
        .bind(&a1)
        .execute(&w.pool)
        .await
        .unwrap();
    Leaving {
        w,
        case,
        event,
        keeper,
        handler,
        viewer,
        leaver,
    }
}

pub(super) async fn read(ctx: &Ctx, uri: &str) -> Value {
    let (status, body) = ctx.call("GET", uri, None).await;
    assert_eq!(status, StatusCode::OK, "{uri}: {body}");
    body
}

impl Leaving {
    /// Each reader with whether the reason and whether the words reach them.
    fn readers(&self) -> [(&'static str, &Ctx, bool, bool); 4] {
        [
            ("keeps the record", &self.keeper, true, false),
            ("handles the exit", &self.handler, true, true),
            ("reads exits only", &self.viewer, false, false),
            ("the leaver", &self.leaver, false, false),
        ]
    }

    /// `uri` read by each of them: the words, and what stands for the reason there.
    async fn tells(&self, uri: &str, reason: Option<&str>) {
        for (who, ctx, reads_reason, reads_words) in self.readers() {
            let body = read(ctx, uri).await.to_string();
            assert_eq!(body.contains(NOTE), reads_words, "{who}: {body}");
            if let Some(reason) = reason {
                assert_eq!(body.contains(reason), reads_reason, "{who}: {body}");
            }
            let withheld = body.contains("reason_withheld");
            assert_eq!(withheld, !reads_reason, "{who}: {body}");
        }
    }

    /// As the owner of the database, past the guards of the tables: stages what no command writes.
    pub(super) async fn stage(&self, sql: sqlx::AssertSqlSafe<&'static str>) {
        let mut tx = self.w.pool.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(tx.as_mut())
            .await
            .unwrap();
        let done = sqlx::query(sql).bind(&self.case).execute(tx.as_mut()).await;
        assert_eq!(done.unwrap().rows_affected(), 1);
        tx.commit().await.unwrap();
    }

    /// The figures the settlement step writes.
    pub(super) async fn settled(&self) {
        self.stage(sqlx::AssertSqlSafe(
            "INSERT INTO employee_exit_settlement_packages (org_id, exit_case_id, employee_id, status, \
             service_days, severance_pay_won) \
             SELECT org_id, id, employee_id, 'READY_FOR_APPROVAL', 400, 9000000 \
               FROM employee_exit_cases WHERE id = $1::uuid \
             ON CONFLICT (org_id, exit_case_id) DO UPDATE SET severance_pay_won = 9000000",
        ))
        .await;
    }
}

/// The words, the reason and the severance amount an exit case shows.
fn opened(case: &Value) -> (bool, bool, bool) {
    let package = &case["settlement_package"];
    let amounts = package["severance_pay_won"] == 9_000_000;
    assert_eq!(package["figures_withheld"] == true, !amounts, "{case}");
    (
        case["site_manager_note"] == NOTE,
        case["exit_reason_code"] == CODE,
        amounts,
    )
}

/// `result` kept as the answer to an earlier request of `ctx`, read again.
async fn kept(l: &Leaving, ctx: &Ctx, result: &Value) -> Value {
    let touched = json!([{ "type": "employee_exit_case", "id": &l.case }]);
    // rls-arming: ok owner stages an answer kept before the rights changed.
    let key: String = sqlx::query_scalar(
        "INSERT INTO command_outcomes (org_id, actor_id, idempotency_key, command, \
             request_fingerprint, state, result, touched, settled_at) \
         VALUES ($1, $2, gen_random_uuid()::text, 'POST /api/v1/hr/exit-cases/{id}/confirm', \
             repeat('a', 64), 'APPLIED', $3, $4, now()) RETURNING idempotency_key",
    )
    .bind(l.w.org)
    .bind(ctx.user.as_uuid())
    .bind(result)
    .bind(touched)
    .fetch_one(&l.w.pool)
    .await
    .unwrap();
    read(ctx, &format!("/api/v1/requests/{key}")).await["result"].clone()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_exit_case_and_its_lists(pool: PgPool) {
    let l = leaving(pool).await;
    let one = format!("/api/v1/hr/exit-cases/{}", l.case);
    for uri in [
        "/api/v1/hr/exit-cases",
        &one,
        "/api/v1/hr/absence-exit-dashboard",
    ] {
        l.tells(uri, Some(CODE)).await;
    }
    // The person, the last working day and the stage are read by everybody who may open the case.
    for ctx in [&l.viewer, &l.leaver] {
        let case = read(ctx, &one).await;
        assert_eq!(case["employee_id"], l.w.a1);
        assert_eq!(case["status"], "HR_CONFIRMED");
        assert!(case["effective_exit_date"].is_string(), "{case}");
        for name in ["reported_by_name", "hr_confirmed_by_name", "closed_by_name"] {
            assert_eq!(case[name], Value::Null, "{case}");
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_history_of_the_person(pool: PgPool) {
    let l = leaving(pool).await;
    let uri = format!("/api/v1/employees/{}/lifecycle-events", l.w.a1);
    l.tells(&uri, None).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_personnel_order_and_what_it_can_name(pool: PgPool) {
    let l = leaving(pool).await;
    // Composing orders is for whoever keeps the records of the whole company.
    let uri = "/api/v1/appointment-notices/candidates";
    for ctx in [&l.keeper, &l.leaver] {
        let offered = read(ctx, uri).await.to_string();
        assert!(offered.contains(&l.event), "{offered}");
        assert!(!offered.contains(NOTE), "{offered}");
    }
    let order = json!({ "title": "Personnel order", "notice_date": support::today_kst(),
                        "event_ids": [&l.event] });
    let uri = "/api/v1/appointment-notices";
    let (status, order) = l.keeper.call("POST", uri, Some(order)).await;
    assert!(status.is_success(), "{status} {order}");
    assert!(!order.to_string().contains(NOTE), "{order}");
    let order = format!("{uri}/{}", order["id"].as_str().unwrap());
    l.tells(&order, None).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_steps_of_the_exit(pool: PgPool) {
    let l = leaving(pool).await;
    // The words a withdrawn exit keeps.
    l.stage(sqlx::AssertSqlSafe(
        "UPDATE lifecycle_cases SET cancellation_reason = \
             (SELECT site_manager_note FROM employee_exit_cases WHERE id = $1::uuid) \
         WHERE id = $1::uuid",
    ))
    .await;
    for uri in [
        format!("/api/v1/employees/{}/lifecycle-cases", l.w.a1),
        format!("/api/v1/lifecycle-cases/{}", l.case),
    ] {
        for (who, ctx, reason, words) in l.readers() {
            let body = read(ctx, &uri).await.to_string();
            assert_eq!(body.contains(NOTE), words, "{who}: {body}");
            assert_eq!(body.contains(STEP), reason, "{who}: {body}");
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_kept_answer_of_an_earlier_request(pool: PgPool) {
    let l = leaving(pool).await;
    let case = read(&l.w.ops, &format!("/api/v1/hr/exit-cases/{}", l.case)).await;
    let history = format!("/api/v1/employees/{}/lifecycle-events", l.w.a1);
    let history = read(&l.w.ops, &history).await;
    for (result, reason) in [(case, Some(CODE)), (history, None)] {
        for (who, ctx, reads_reason, reads_words) in l.readers() {
            let body = kept(&l, ctx, &result).await.to_string();
            assert_eq!(body.contains(NOTE), reads_words, "{who}: {body}");
            if let Some(reason) = reason {
                assert_eq!(body.contains(reason), reads_reason, "{who}: {body}");
            }
            let withheld = body.contains("reason_withheld");
            assert_eq!(withheld, !reads_reason, "{who}: {body}");
        }
    }
}

/// A leader who handles the exits of a department reads why, so that they never write over a reason
/// they were not shown; the amounts stay closed to them, and open from the workplace upwards.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_opens_the_words_and_a_workplace_the_amounts_too(pool: PgPool) {
    let mut l = leaving(pool).await;
    l.settled().await;
    let uri = format!("/api/v1/hr/exit-cases/{}", l.case);
    let whole = read(&l.w.ops, &uri).await;
    let nodes = [
        ("DEPARTMENT", l.w.dept_x.clone(), (true, true, false)),
        ("DEPARTMENT", l.w.dept_y.clone(), (false, false, false)),
        ("WORKPLACE", l.w.wp_a.clone(), (true, true, true)),
    ];
    for (kind, node, expected) in nodes {
        let lines = [
            ("hr_basic", "view", "TENANT", None),
            ("exit", "edit", kind, Some(node.as_str())),
        ];
        let ctx = holding(&mut l.w, &lines).await;
        assert_eq!(opened(&read(&ctx, &uri).await), expected, "{kind}");
        assert_eq!(opened(&kept(&l, &ctx, &whole).await), expected, "{kind}");
    }
}

/// A workplace still to be confirmed has no branch, and neither has the exit recorded there.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_legal_entity_opens_everything_where_the_workplace_has_no_branch(pool: PgPool) {
    let mut l = leaving(pool).await;
    l.settled().await;
    for sql in [
        "UPDATE workplaces SET default_branch_id = NULL, needs_confirmation = true WHERE id = \
             (SELECT ea.workplace_id FROM employment_resolved_assignments ea JOIN employee_exit_cases c \
                ON c.employee_id = ea.employee_id WHERE c.id = $1::uuid)",
        "UPDATE employee_exit_cases SET branch_id = NULL WHERE id = $1::uuid",
    ] {
        l.stage(sqlx::AssertSqlSafe(sql)).await;
    }
    let uri = format!("/api/v1/hr/exit-cases/{}", l.case);
    let whole = read(&l.w.ops, &uri).await;
    let (le_a, le_b) = (l.w.le_a.clone(), l.w.le_b.clone());
    for (node, all) in [(le_a, true), (le_b, false)] {
        let lines = [
            ("hr_basic", "view", "TENANT", None),
            ("exit", "edit", "LEGAL_ENTITY", Some(node.as_str())),
        ];
        let ctx = holding(&mut l.w, &lines).await;
        assert_eq!(opened(&read(&ctx, &uri).await), (all, all, all));
        assert_eq!(opened(&kept(&l, &ctx, &whole).await), (all, all, all));
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! A payroll request takes every attendance month its overtime checks read before the run, the
//! order the closes of those months take them, and never the organization's payroll key.
use super::*;
use console_attendance_application::CloseMonth;
use console_platform_db::period_lock::lock_attendance_month;
use console_platform_test_support::overlap::overlap;
use std::future::Future;

type Reply = (StatusCode, Value);

/// A June run with overtime claimed on 2 and 29 June and a hold carried from 29 May. June is
/// closed; the week from 29 June runs into July. May and July are open and ready to close.
struct Run {
    pool: PgPool,
    w: attendance::World,
    keys: Keys,
    rt: PgPool,
    id: Uuid,
    carried: Uuid,
    row: Value,
    clerk: String,
    reviewer: String,
}

impl Run {
    async fn calculated(pool: PgPool) -> Self {
        let org = OrgId::one();
        seed_org(&pool, org).await;
        let w = attendance::world(pool.clone()).await;
        let employee = w.people[0];
        for closing in [
            "UPDATE employment_assignments SET valid_to = '2026-07-01' WHERE $1::uuid IS NOT NULL",
            "UPDATE employees SET hire_date = CASE WHEN id = $1 THEN DATE '2026-05-29' ELSE '2026-06-01' END",
        ] {
            sqlx::query(closing)
                .bind(employee)
                .execute(&pool)
                .await
                .unwrap();
        }
        let (held, first, last) = (
            date!(2026 - 05 - 29),
            date!(2026 - 06 - 02),
            date!(2026 - 06 - 29),
        );
        let entries = [
            recorded_day(&w, employee, first).await,
            entry_on(&w, employee, last, "9-19").await,
        ];
        let held_entry = entry_on(&w, employee, held, "9-18").await;
        carried_nonwork::disposition(&w, held, 1080, 1140).await;
        let mut items = vec![];
        for (date, entry) in [first, last].into_iter().zip(entries) {
            items.push(
                json!({"work":{"employee_id":employee,"work_date":date.to_string(),
                "from_minutes":1080,"to_minutes":1140,"entry_id":entry,"evidence_kind":"DECISION",
                "evidence_id":approved_on(&w, employee, date).await},
                "pay_component":"OVERTIME","imported_won":50000,"entitlement_won":50000}),
            );
        }
        let row = json!({"employee_id":employee,"source_ref":"VERIFIED-JUNE","expected_revision":0,
            "payroll":{"monthly_gross_pay_won":3000000,"base_pay_won":2900000,"overtime_pay_won":100000,
              "nts_tax_row":{"table_version":"verified","monthly_income_tax_won":74350,"local_income_tax_won":7430}},
            "reconciliation":{"imported_gross_won":3000000,"items":items}});
        let (keys, rt) = (Keys::generate(), runtime_role_pool(&pool).await);
        let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
        let reviewer = seed_user(&pool, org, "EXECUTIVE", None).await;
        pay_view::grant_manage(&pool, org, actor, None).await;
        pay_view::grant_manage(&pool, org, reviewer, None).await;
        let clerk = keys.token(&pool, actor, org, "EXECUTIVE").await;
        let reviewer = keys.token(&pool, reviewer, org, "EXECUTIVE").await;
        seed_period_lock(&pool, org).await;
        let id = closed(&pool, &rt, &keys, &clerk, actor, employee).await;
        sqlx::query(
            "INSERT INTO attendance_month_closes (org_id, month, checks, attested_by, period_lock_id) \
             SELECT org_id, period_start, '{}'::jsonb, $1, id FROM period_locks",
        )
        .bind(actor.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
        let original = seed_run(&pool, org, actor).await;
        let carried = sqlx::query_scalar(
            "INSERT INTO payroll_run_exceptions (org_id, run_id, employee_id, employee_display_name, \
             kind, severity, summary_ko, detail, carried_from_run_id) \
             VALUES ($1, $2, $3, 'Employee', 'OVERTIME_ALLOWANCE', 'warn', 'Overtime settlement review', $4, $5) \
             RETURNING id",
        )
        .bind(w.org)
        .bind(id)
        .bind(employee)
        .bind(json!({"attendance_holds":[{"employee_id":employee,"work_date":"2026-05-29",
            "entry_id":held_entry,"from_minutes":1080,"to_minutes":1140}]}))
        .bind(original)
        .fetch_one(&pool)
        .await
        .unwrap();
        let run = Self {
            pool,
            w,
            keys,
            rt,
            id,
            carried,
            row,
            clerk,
            reviewer,
        };
        ok(run.upload(0).await);
        run
    }

    async fn post(&self, token: &str, command: &str, body: Option<Value>) -> Reply {
        let uri = format!("/api/v1/payroll/runs/{}/{command}", self.id);
        send(&self.rt, &self.keys, "POST", &uri, token, body).await
    }

    async fn upload(&self, revision: i64) -> Reply {
        let mut row = self.row.clone();
        row["expected_revision"] = json!(revision);
        self.post(
            &self.clerk,
            "wage-sources",
            Some(json!({"wage_sources":[row]})),
        )
        .await
    }

    async fn confirm(&self) -> Reply {
        let command = format!("exceptions/{}/resolve", self.carried);
        let list = format!("/api/v1/payroll/runs/{}/exceptions", self.id);
        let (_, shown) = send(&self.rt, &self.keys, "GET", &list, &self.clerk, None).await;
        let body = json!({"action":"CONFIRM", "expected_version": shown["decision_version"]});
        self.post(&self.clerk, &command, Some(body)).await
    }

    async fn submit(&self) {
        ok(self.post(&self.clerk, "submit", None).await);
    }

    async fn approve(&self) -> Reply {
        let run = format!("/api/v1/payroll/runs/{}", self.id);
        let (_, shown) = send(&self.rt, &self.keys, "GET", &run, &self.reviewer, None).await;
        let body = json!({"decision":"APPROVE", "expected_version": shown["decision_version"]});
        self.post(&self.reviewer, "decision", Some(body)).await
    }

    async fn close(&self, month: &str) -> Result<(), String> {
        let close = CloseMonth {
            month: month.into(),
            branch_scope: None,
            attest: true,
        };
        let closed = self.w.store.close_month(&self.w.hr(), close).await;
        closed.map(drop).map_err(|refused| format!("{refused:?}"))
    }

    /// Whether the run is free to lock while `request` waits for May, as each must.
    async fn free_while_waiting(&self, request: impl Future<Output = Reply>) -> bool {
        let mut may = self.pool.begin().await.unwrap();
        lock_attendance_month(&mut may, self.w.org, date!(2026 - 05 - 01))
            .await
            .unwrap();
        let locked =
            sqlx::query("SELECT 1 FROM payroll_draft_runs WHERE id = $1 FOR UPDATE NOWAIT")
                .bind(self.id)
                .fetch_one(&self.pool);
        let beside = overlap(&self.pool, may, request, locked).await;
        assert!(beside.overlapped, "the request did not wait for May");
        ok(beside.first);
        beside.second.is_ok()
    }

    /// Whether the close of `month` finishes while `request` has its months and waits for the
    /// run. Both must finish in the end.
    async fn closes_during(&self, month: &str, request: impl Future<Output = Reply>) -> bool {
        let mut row = self.pool.begin().await.unwrap();
        sqlx::query("SELECT 1 FROM payroll_draft_runs WHERE id = $1 FOR UPDATE")
            .bind(self.id)
            .execute(row.as_mut())
            .await
            .unwrap();
        let beside = overlap(&self.pool, row, request, self.close(month)).await;
        assert!(beside.overlapped, "the request did not wait for the run");
        beside.second.unwrap();
        ok(beside.first);
        beside.meanwhile
    }
}

fn ok((status, body): Reply) {
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_lets_the_next_month_close(pool: PgPool) {
    let run = Run::calculated(pool).await;
    ok(run.confirm().await);
    run.submit().await;
    assert!(run.closes_during("2026-07", run.approve()).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_wage_upload_lets_the_next_month_close(pool: PgPool) {
    let run = Run::calculated(pool).await;
    assert!(run.closes_during("2026-07", run.upload(1)).await);
}

/// The carried hold is checked in May: the close of May waits for the approval, and both finish.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_and_the_close_of_a_carried_holds_month_both_finish(pool: PgPool) {
    let run = Run::calculated(pool).await;
    ok(run.confirm().await);
    run.submit().await;
    assert!(!run.closes_during("2026-05", run.approve()).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn no_request_holds_the_run_while_it_waits_for_a_month(pool: PgPool) {
    let run = Run::calculated(pool).await;
    let confirm = run.free_while_waiting(run.confirm()).await;
    let upload = run.free_while_waiting(run.upload(1)).await;
    run.submit().await;
    let approve = run.free_while_waiting(run.approve()).await;
    assert_eq!((confirm, upload, approve), (true, true, true));
}

/// The first of two approvals takes the months of the run's checks as the last does, and holds up
/// the close of no other month.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_that_is_not_the_last_lets_the_next_month_close(pool: PgPool) {
    let run = Run::calculated(pool).await;
    ok(run.confirm().await);
    run.submit().await;
    sqlx::query(
        "INSERT INTO payroll_run_approval_steps (org_id, run_id, round, step_order, step_kind, role_key) \
         SELECT org_id, run_id, round, step_order + 1, step_kind, role_key \
         FROM payroll_run_approval_steps WHERE run_id = $1",
    )
    .bind(run.id)
    .execute(&run.pool)
    .await
    .unwrap();
    assert!(run.closes_during("2026-07", run.approve()).await);
    let status: String = sqlx::query_scalar("SELECT status FROM payroll_draft_runs WHERE id = $1")
        .bind(run.id)
        .fetch_one(&run.pool)
        .await
        .unwrap();
    assert_eq!(status, "SUBMITTED");
}

/// A claim after the run's attendance period is refused before any month is locked for it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_claim_after_the_cutoff_is_refused_without_waiting_for_its_month(pool: PgPool) {
    let mut run = Run::calculated(pool).await;
    for after in ["2026-07-01", "9999-12-31"] {
        run.row["reconciliation"]["items"][1]["work"]["work_date"] = json!(after);
        let mut held = run.pool.begin().await.unwrap();
        lock_attendance_month(&mut held, run.w.org, date!(2026 - 07 - 01))
            .await
            .unwrap();
        let upload = overlap(&run.pool, held, run.upload(1), async {}).await;
        assert!(!upload.overlapped, "the upload waited for July: {after}");
        let (status, body) = upload.first;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
    }
}

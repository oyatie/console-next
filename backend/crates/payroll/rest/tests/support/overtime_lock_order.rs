// SPDX-License-Identifier: LicenseRef-Proprietary
//! A payroll request takes every attendance month its overtime checks read before the
//! organization's payroll key and before the run, the order the closes of those months take them.
use super::*;
use console_attendance_application::CloseMonth;
use console_platform_db::period_lock::{
    PeriodLockDomain, lock_attendance_month, lock_period_lock_key,
};
use std::future::Future;

type Reply = (StatusCode, Value);

/// A June run with overtime claimed on 2 and 29 June and a hold carried from 29 May. June is
/// closed, so a lock of its month also takes the payroll key; the week from 29 June runs into
/// July. May and July are open and ready to close.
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
        self.post(&self.clerk, &command, Some(json!({"action":"CONFIRM"})))
            .await
    }

    async fn submit(&self) {
        ok(self.post(&self.clerk, "submit", None).await);
    }

    async fn approve(&self) -> Reply {
        self.post(
            &self.reviewer,
            "decision",
            Some(json!({"decision":"APPROVE"})),
        )
        .await
    }

    /// Runs `request` until it waits for the payroll key held here, then starts the close of
    /// `month`, and lets the key go once the close waits too. Both must finish.
    async fn beside_close_of(&self, month: &str, request: impl Future<Output = Reply>) {
        let mut key = self.pool.begin().await.unwrap();
        lock_period_lock_key(&mut key, PeriodLockDomain::Payroll, self.w.org)
            .await
            .unwrap();
        let close = async {
            waiting(&self.pool, 1).await;
            let close = CloseMonth {
                month: month.into(),
                branch_scope: None,
                attest: true,
            };
            self.w.store.close_month(&self.w.hr(), close).await
        };
        let release = async {
            waiting(&self.pool, 2).await;
            key.commit().await.unwrap();
        };
        let (reply, close, ()) = tokio::join!(request, close, release);
        assert!(close.is_ok(), "{:?}", close.err());
        ok(reply);
    }

    /// Whether the run is free to lock while `request` waits for May.
    async fn free_while_waiting(&self, request: impl Future<Output = Reply>) -> bool {
        let mut may = self.pool.begin().await.unwrap();
        lock_attendance_month(&mut may, self.w.org, date!(2026 - 05 - 01))
            .await
            .unwrap();
        let look = async {
            waiting(&self.pool, 1).await;
            let locked =
                sqlx::query("SELECT 1 FROM payroll_draft_runs WHERE id = $1 FOR UPDATE NOWAIT")
                    .bind(self.id)
                    .fetch_one(&self.pool)
                    .await;
            may.commit().await.unwrap();
            locked.is_ok()
        };
        let (reply, free) = tokio::join!(request, look);
        ok(reply);
        free
    }
}

fn ok((status, body): Reply) {
    assert_eq!(status, StatusCode::OK, "{body}");
}

/// Returns once `count` sessions wait for an advisory lock in this test's database.
async fn waiting(pool: &PgPool, count: i64) {
    let seen = async {
        while sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND NOT granted \
             AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
        )
        .fetch_one(pool)
        .await
        .unwrap()
            < count
        {}
    };
    tokio::time::timeout(std::time::Duration::from_secs(30), seen)
        .await
        .expect("the requests must wait for each other's locks");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_and_the_close_of_the_next_month_both_finish(pool: PgPool) {
    let run = Run::calculated(pool).await;
    ok(run.confirm().await);
    run.submit().await;
    run.beside_close_of("2026-07", run.approve()).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approval_and_the_close_of_a_carried_holds_month_both_finish(pool: PgPool) {
    let run = Run::calculated(pool).await;
    ok(run.confirm().await);
    run.submit().await;
    run.beside_close_of("2026-05", run.approve()).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_wage_upload_and_the_close_of_the_next_month_both_finish(pool: PgPool) {
    let run = Run::calculated(pool).await;
    run.beside_close_of("2026-07", run.upload(1)).await;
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

/// The months are locked before the claims are checked against the run's cutoff.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_claim_on_the_last_day_a_date_can_hold_is_refused(pool: PgPool) {
    let mut run = Run::calculated(pool).await;
    run.row["reconciliation"]["items"][1]["work"]["work_date"] = json!("9999-12-31");
    let (status, body) = run.upload(1).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
}

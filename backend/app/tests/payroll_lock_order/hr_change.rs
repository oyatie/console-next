// SPDX-License-Identifier: LicenseRef-Proprietary
//! An HR change locks the person and then asks for the payroll key. Beside it runs each write
//! that has the key while its rows refer to the person: both finish, whichever comes first.
use super::*;
use console_payroll_adapter_postgres::pay_run::stage_draft_run_in_tx;
use console_platform_db::period_lock::{PeriodLockDomain, lock_period_lock_key};
use console_workflow_domain::StagePayrollDraft;
use sqlx::AssertSqlSafe;
use std::future::{Future, ready};
use time::macros::date;

/// Someone at the first of two workplaces of a run's legal entity, their October recorded as
/// planned, and the staged October run of its pay group.
pub(super) struct World {
    pub(super) t: Tenant,
    pub(super) run: Uuid,
    pub(super) person: Uuid,
    pub(super) sites: [Uuid; 2],
    branches: [Uuid; 2],
}

pub(super) async fn world(pool: PgPool) -> World {
    let t = tenant(pool).await;
    let (org, maker) = (t.org, *t.maker.as_uuid());
    let run = fixtures::payroll_run(&t.pool, org, maker, "STAGED", "October").await;
    let entity = fixtures::run_entity(&t.pool, run).await;
    let person: Uuid = sqlx::query_scalar("SELECT employee_id FROM users WHERE id = $1")
        .bind(t.checker.user.as_uuid())
        .fetch_one(&t.pool)
        .await
        .unwrap();
    let [region, batch, pattern] = [Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4()];
    let (sites, branches) = (
        [Uuid::new_v4(), Uuid::new_v4()],
        [Uuid::new_v4(), Uuid::new_v4()],
    );
    let day = json!({"kind":"WORK","shift":{"start":540,"end":780,"breaks":[]}});
    let week = json!({"kind":"WEEKLY","days":vec![day; 7]});
    let [site, other] = sites;
    let [branch, other_branch] = branches;
    sqlx::raw_sql(AssertSqlSafe(format!(
        "UPDATE payroll_draft_runs SET attribution_month = '2026-10-01', pay_date = '2026-10-30', \
           period_start = '2026-10-01', period_end = '2026-10-31', \
           variable_period_start = '2026-10-01', variable_period_end = '2026-10-31' WHERE id = '{run}'; \
         INSERT INTO regions (id, name, org_id) VALUES ('{region}', 'Region', '{org}'); \
         INSERT INTO branches (id, region_id, name, org_id) VALUES \
           ('{branch}', '{region}', 'First', '{org}'), ('{other_branch}', '{region}', 'Second', '{org}'); \
         INSERT INTO workplaces (org_id, id, legal_entity_id, default_branch_id, needs_confirmation, created_change_mode) VALUES \
           ('{org}', '{site}', '{entity}', '{branch}', true, 'MIGRATION'), \
           ('{org}', '{other}', '{entity}', '{other_branch}', true, 'MIGRATION'); \
         UPDATE employees SET hire_date = '2026-01-01', employee_number = 'E-1' WHERE id = '{person}'; \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
           VALUES ('{org}', '{person}', '{entity}', '{site}', '2026-01-01', 'HIRE', '{maker}', gen_random_uuid()); \
         INSERT INTO attendance_work_patterns (id, org_id, name, kind, spec, weekly_minutes, cycle_days, created_by, idempotency_key, request_fingerprint) \
           VALUES ('{pattern}', '{org}', 'Every day', 'WEEKLY', '{week}', 1680, 7, '{maker}', 'every-day-pattern', repeat('a', 64)); \
         INSERT INTO attendance_schedule_layers (id, org_id, scope_kind, legal_entity_id, pattern_id, effective_from, version, created_by, idempotency_key, request_fingerprint) \
           VALUES (gen_random_uuid(), '{org}', 'LEGAL_ENTITY', '{entity}', '{pattern}', '2026-01-01', 1, '{maker}', 'every-day-pattern-layer', repeat('b', 64)); \
         INSERT INTO attendance_batches (id, org_id, source, evidence_kind, cells, created_by, idempotency_key, request_fingerprint) \
           VALUES ('{batch}', '{org}', 'BULK', 'PAPER_SHEET', 31, '{maker}', 'october-entries-batch', repeat('c', 64)); \
         INSERT INTO attendance_entries (org_id, batch_id, employee_id, work_date, kind, segments, created_by) \
           SELECT '{org}', '{batch}', '{person}', d::date, 'TIMES', '[{{\"start\":540,\"end\":780}}]', '{maker}' \
           FROM generate_series(date '2026-10-01', '2026-10-31', interval '1 day') d"
    )))
    .execute(&t.pool)
    .await
    .unwrap();
    World {
        t,
        run,
        person,
        sites,
        branches,
    }
}

impl World {
    pub(super) async fn close_october(&self) -> (StatusCode, Value) {
        let body = json!({"month":"2026-10","attest":true});
        self.t
            .clerk
            .call("POST", "/api/v1/attendance/closes", Some(body))
            .await
    }

    async fn transfer(&self) -> (StatusCode, Value) {
        let body = json!({"event_type":"TRANSFER","effective_date":http::today_kst(),
            "comment":"moved","to_workplace_id":self.sites[1]});
        let uri = format!("/api/v1/employees/{}/lifecycle-events", self.person);
        self.t.clerk.call("POST", &uri, Some(body)).await
    }

    async fn home_branch(&self) -> Option<Uuid> {
        sqlx::query_scalar("SELECT home_branch_id FROM employees WHERE id = $1")
            .bind(self.person)
            .fetch_one(&self.t.pool)
            .await
            .unwrap()
    }

    /// Runs `write`, which waits for the payroll key before its rows refer to the person, beside
    /// `change`, which has the person's row when it asks for the key behind it.
    async fn beside<A>(
        &self,
        write: impl Future<Output = A>,
        change: impl Future<Output = (StatusCode, Value)>,
    ) -> A {
        let mut key = self.t.pool.begin().await.unwrap();
        lock_period_lock_key(&mut key, PeriodLockDomain::Payroll, self.t.org)
            .await
            .unwrap();
        let beside = overlap(&self.t.pool, key, write, change).await;
        assert!(beside.overlapped, "the write did not wait for the key");
        assert!(!beside.meanwhile, "the HR change did not wait for the key");
        ok(beside.second);
        beside.first
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_organization_close_and_an_hr_change_both_finish(pool: PgPool) {
    let w = world(pool).await;
    let (status, body) = w.beside(w.close_october(), w.t.promote(w.person)).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_organization_close_and_a_transfer_both_finish(pool: PgPool) {
    let w = world(pool).await;
    let (status, body) = w.beside(w.close_october(), w.transfer()).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(w.home_branch().await, Some(w.branches[1]));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payroll_close_and_an_hr_change_both_finish(pool: PgPool) {
    let w = world(pool).await;
    let (status, body) = w.close_october().await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let uri = format!("/api/v1/payroll/runs/{}/close-attendance", w.run);
    let close = w.t.clerk.call("POST", &uri, Some(json!({"attest":true})));
    ok(w.beside(close, w.t.promote(w.person)).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_pay_group_membership_and_an_hr_change_both_finish(pool: PgPool) {
    let w = world(pool).await;
    let group: Uuid =
        sqlx::query_scalar("SELECT pay_group_id FROM payroll_draft_runs WHERE id = $1")
            .bind(w.run)
            .fetch_one(&w.t.pool)
            .await
            .unwrap();
    let body = json!({"pay_group_id":group,"employee_id":w.person,"expected_pay_group_id":null,
        "effective_from":"2026-01-01"});
    let uri = "/api/v1/payroll/pay-group-memberships";
    let assign = w.t.clerk.call("POST", uri, Some(body));
    ok(w.beside(assign, w.t.promote(w.person)).await);
}

/// The workflow drain stages the draft in its own transaction, so no route reaches this.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn staging_a_draft_and_an_hr_change_both_finish(pool: PgPool) {
    let w = world(pool).await;
    // The column the roster knows an attendance row by.
    let row = json!({"\u{cd9c}\u{adfc}":"09:00"});
    let (org, import) = (w.t.org, Uuid::new_v4());
    sqlx::raw_sql(AssertSqlSafe(format!(
        "BEGIN; SET LOCAL session_replication_role = replica; \
         INSERT INTO data_import_runs (id, org_id, entity_type, status, source_filename, source_format, source_sha256, pay_period_start, pay_period_end) \
           VALUES ('{import}', '{org}', 'employee_hr', 'APPLIED', 'book.xlsx', 'xlsx', repeat('a', 64), '2026-11-01', '2026-11-30'); \
         INSERT INTO data_import_rows (org_id, run_id, source_sheet, source_row, source_key, row_status, raw_row, canonical_row) \
           SELECT '{org}', '{import}', 's', 1, 'row-1', 'CANDIDATE', '{row}', jsonb_build_object('source_key', source_key) \
           FROM employees WHERE id = '{}'; COMMIT",
        w.person
    )))
    .execute(&w.t.pool)
    .await
    .unwrap();
    let draft = StagePayrollDraft {
        org: OrgId::from_uuid(org),
        outbox_event_id: Uuid::new_v4(),
        run_id: Uuid::new_v4(),
        period_start: Some(date!(2026 - 11 - 01)),
        period_end: Some(date!(2026 - 11 - 30)),
        connector: Some("m2".to_owned()),
        job: Some("payroll_draft".to_owned()),
    };
    let staged = async {
        let mut tx = w.t.pool.begin().await.unwrap();
        stage_draft_run_in_tx(&mut tx, org, &draft).await?;
        tx.commit().await.unwrap();
        Ok::<_, console_payroll_adapter_postgres::pay_run::StageDraftError>(())
    };
    w.beside(staged, w.t.promote(w.person)).await.unwrap();
    let lines: i64 =
        sqlx::query_scalar("SELECT count(*) FROM payroll_draft_lines WHERE employee_id = $1")
            .bind(w.person)
            .fetch_one(&w.t.pool)
            .await
            .unwrap();
    assert_eq!(lines, 1);
}

/// The clock-in's record refers to the person before it asks for the key. The transfer has the
/// key by then, and the routing its new assignment triggers locks the person again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_transfer_and_a_clock_in_both_finish(pool: PgPool) {
    let w = world(pool).await;
    attendance_grants::grant(&w.t.pool, OrgId::from_uuid(w.t.org), w.t.checker.user, None).await;
    let assignments =
        w.t.holding("LOCK TABLE employment_assignments IN SHARE ROW EXCLUSIVE MODE")
            .await;
    let punch = json!({"kind":"CLOCK_IN","idempotency_key":"beside-transfer"});
    let uri = "/api/v1/hr/attendance-records/me";
    let clock_in = w.t.checker.call("POST", uri, Some(punch));
    let beside = overlap(&w.t.pool, assignments, w.transfer(), clock_in).await;
    assert!(beside.overlapped && !beside.meanwhile);
    ok(beside.first);
    ok(beside.second);
    assert_eq!(w.home_branch().await, Some(w.branches[1]));
}

/// A payroll or attendance row for the person is being written: no HR edit waits for it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn no_hr_edit_waits_for_a_row_that_refers_to_the_person(pool: PgPool) {
    let w = world(pool).await;
    let root = format!("/api/v1/employees/{}", w.person);
    for (method, path, body) in [
        (
            "PATCH",
            "",
            json!({"changes":{"hire_date":"2026-01-02"},"reason_code":"DATA_ENTRY_ERROR","expected_updated_at":null}),
        ),
        (
            "POST",
            "/employee-number",
            json!({"new_number":"E-2","effective_date":"2026-10-10","reason_code":"NUMBERING_SCHEME_CHANGE","expected_updated_at":null}),
        ),
        (
            "POST",
            "/contracts",
            json!({"kind":"OPEN_ENDED","start_date":"2026-10-10","wage_won":3000000,"pay_unit":"MONTHLY","weekly_minutes":2400}),
        ),
    ] {
        let (_, read) = w.t.clerk.call("GET", &root, None).await;
        let mut body = body;
        if let Some(seen) = body.get_mut("expected_updated_at") {
            *seen = read["employee"]["updated_at"].clone();
        }
        let row = w.t.holding("SELECT 1 FROM employees FOR KEY SHARE").await;
        let uri = format!("{root}{path}");
        let edit = w.t.clerk.call(method, &uri, Some(body));
        let beside = overlap(&w.t.pool, row, ready(()), edit).await;
        let (status, body) = beside.second;
        assert!(status.is_success(), "{method} {path}: {body}");
        assert!(beside.meanwhile, "{method} {path} waited");
    }
}

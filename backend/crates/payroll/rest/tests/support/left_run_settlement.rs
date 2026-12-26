// SPDX-License-Identifier: LicenseRef-Proprietary
//! Overtime itemized on a run for someone who then left it: their month is reopened for a move to
//! another company or an exit and closed again, and the calculation takes their line out. What the
//! run would have paid them is paid by nobody, until their line comes back.
use super::*;
use console_platform_test_support::seed_branch;

#[path = "left_run_together.rs"]
mod together;

const BASE: i64 = 2_000_000;
const HOUR: i64 = 50_000;

/// Last month's run of the shop's company, with an approved hour of its first person itemized and
/// calculated, and another company nobody works for yet.
struct Left {
    shop: Shop,
    month: Date,
    run: Uuid,
    /// The approved hour, as an upload names it.
    hour: Value,
    entity: Uuid,
    workplace: Uuid,
    group: Uuid,
}

impl Left {
    async fn new(pool: PgPool) -> Self {
        Self::closed_by(pool, async |shop, month| shop.close_month(month).await).await
    }

    /// The same, `close` closing the month.
    async fn closed_by(pool: PgPool, close: impl AsyncFnOnce(&Shop, Date)) -> Self {
        let shop = shop(pool.clone()).await;
        let month = month_from_now(-1);
        let who = shop.w.people[0];
        let branch = *seed_branch(&pool, "r", "Elsewhere").await.as_uuid();
        let (entity, workplace): (Uuid, Uuid) = sqlx::query_as(
            "WITH e AS (INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode) \
               VALUES ($1, gen_random_uuid(), true, 'MIGRATION') RETURNING org_id, id) \
             INSERT INTO workplaces (org_id, id, legal_entity_id, default_branch_id, needs_confirmation, created_change_mode) \
             SELECT org_id, gen_random_uuid(), id, $2, true, 'MIGRATION' FROM e RETURNING legal_entity_id, id",
        )
        .bind(shop.w.org)
        .bind(branch)
        .fetch_one(&pool)
        .await
        .unwrap();
        let group = together::group_like(&shop, entity).await;
        let hr = shop.w.hr();
        let hours = attendance::office("The same hours");
        let created = shop
            .w
            .store
            .create_pattern(&hr, &attendance::key(), hours)
            .await;
        let input = attendance::assign(
            Level::LegalEntity,
            entity,
            created.unwrap().0.id,
            month_from_now(-3),
        );
        let assigned = shop
            .w
            .store
            .assign_schedule(&hr, &attendance::key(), input)
            .await;
        assigned.unwrap();
        let days = shop.work_days(month, last_of(month)).await;
        let day = days[0];
        shop.record(who, &[day], "9-19").await;
        shop.record(who, &days[1..], "=").await;
        for other in &shop.w.people[1..] {
            shop.record(*other, &days, "=").await;
        }
        let entry: Uuid = sqlx::query_scalar(
            "SELECT id FROM attendance_entries WHERE employee_id = $1 AND work_date = $2",
        )
        .bind(who)
        .bind(day)
        .fetch_one(&pool)
        .await
        .unwrap();
        let hour = json!({"employee_id": who, "work_date": day.to_string(), "from_minutes": 1080, "to_minutes": 1140,
            "entry_id": entry, "evidence_kind": "DECISION", "evidence_id": approved_on(&shop.w, who, day).await});
        close(&shop, month).await;
        let run = shop.run(month, last_of(month)).await;
        let left = Self {
            shop,
            month,
            run,
            hour,
            entity,
            workplace,
            group,
        };
        left.close(run).await;
        left.pay(run, 0, HOUR).await;
        left
    }

    async fn close(&self, run: Uuid) {
        let attest = Some(json!({"attest": true}));
        self.shop.done(run, "close-attendance", attest).await;
    }

    /// Uploads everyone's pay to `run`, the hour as worth `HOUR`, of which `due` is still owed.
    async fn upload(&self, run: Uuid, revision: i64, due: i64) -> (StatusCode, Value) {
        let live: Vec<Uuid> = sqlx::query_scalar(
            "SELECT employee_id FROM payroll_draft_lines WHERE run_id = $1 AND calculation_status <> 'VOID'",
        )
        .bind(run)
        .fetch_all(&self.shop.pool)
        .await
        .unwrap();
        let rows = live.into_iter().map(|who| {
            let due = if who == self.shop.w.people[0] { due } else { 0 };
            let mut row = json!({"employee_id": who, "source_ref": "HOURS", "expected_revision": revision,
                "payroll": {"monthly_gross_pay_won": BASE + due, "base_pay_won": BASE, "overtime_pay_won": due,
                    "nts_tax_row": {"table_version": "verified", "monthly_income_tax_won": 19_520, "local_income_tax_won": 1_950}},
                "reconciliation": {"imported_gross_won": BASE, "items": []}});
            if who == self.shop.w.people[0] {
                row["reconciliation"]["items"] = json!([{"work": self.hour, "pay_component": "OVERTIME",
                    "imported_won": 0, "entitlement_won": HOUR}]);
            }
            row
        });
        let rows = Some(json!({"wage_sources": rows.collect::<Vec<_>>()}));
        let shop = &self.shop;
        shop.call(&shop.token, "POST", run, "wage-sources", rows)
            .await
    }

    /// Uploads as [`Self::upload`] does, and confirms what the run then asks about the hour.
    async fn pay(&self, run: Uuid, revision: i64, due: i64) {
        let (status, said) = self.upload(run, revision, due).await;
        assert_eq!(status, StatusCode::OK, "{said}");
        self.answer_it(run, "CONFIRM").await;
    }

    /// Answers the one question the run asks.
    async fn answer_it(&self, run: Uuid, action: &str) {
        let asked = self.shop.asked(run).await;
        assert_eq!(asked.len(), 1, "{asked:?}");
        self.answer(run, &asked[0].0, action).await;
    }

    async fn answer(&self, run: Uuid, question: &str, action: &str) {
        let version = self.shop.version(run).await;
        let answer =
            json!({"action": action, "reason": "Next payroll", "expected_version": version});
        let command = format!("exceptions/{question}/resolve");
        self.shop.done(run, &command, Some(answer)).await;
    }

    /// Closes the month again after `change` to the first person, and calculates the run on it.
    async fn after(&self, change: String) {
        let correct = attendance::seed(&self.shop.pool, change);
        self.shop.reopened(self.month, correct).await;
        self.shop.done(self.run, "calculate", None).await;
    }

    /// Has the first person work at `workplace` of `entity` all along.
    async fn moved(&self, entity: Uuid, workplace: Uuid) {
        let (w, who) = (&self.shop.w, self.shop.w.people[0]);
        self.after(format!(
            "UPDATE employment_assignments SET superseded_at = now() WHERE employee_id = '{who}' AND superseded_at IS NULL; \
             INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
             VALUES ('{}', '{who}', '{entity}', '{workplace}', '2020-01-02', 'HIRE', '{}', gen_random_uuid());",
            w.org, w.admin
        ))
        .await;
    }

    async fn exited(&self, on: Option<Date>) {
        let who = self.shop.w.people[0];
        self.after(match on {
            Some(on) => format!("UPDATE employees SET exit_on = '{on}', employment_status = 'EXITED' WHERE id = '{who}'"),
            None => format!("UPDATE employees SET exit_on = NULL, employment_status = 'ACTIVE' WHERE id = '{who}'"),
        })
        .await;
    }

    /// The first person's line on `run`: whether it is on the run, and its gross pay there.
    async fn line(&self, run: Uuid) -> (bool, Option<i64>) {
        sqlx::query_as(
            "SELECT l.calculation_status <> 'VOID', (SELECT c.gross_won FROM payroll_line_calculations c \
               WHERE c.line_id = l.id ORDER BY c.version DESC LIMIT 1) \
             FROM payroll_draft_lines l WHERE l.run_id = $1 AND l.employee_id = $2",
        )
        .bind(run)
        .bind(self.shop.w.people[0])
        .fetch_one(&self.shop.pool)
        .await
        .unwrap()
    }

    /// How many hours the run says it settles for the first person.
    async fn receipts(&self) -> usize {
        let what = format!("wage-sources?employee_id={}", self.shop.w.people[0]);
        let shop = &self.shop;
        let (status, read) = shop.call(&shop.token, "GET", self.run, &what, None).await;
        assert_eq!(status, StatusCode::OK, "{read}");
        read.as_array().unwrap().len()
    }

    /// Submits the run and decides on it.
    async fn approve(&self, run: Uuid) -> (StatusCode, Value) {
        let version = self.shop.done(run, "submit", None).await["decision_version"].clone();
        let approval = Some(json!({"decision": "APPROVE", "expected_version": version}));
        let shop = &self.shop;
        shop.call(&shop.decider, "POST", run, "decision", approval)
            .await
    }

    async fn paid(&self, run: Uuid) {
        let (status, said) = self.approve(run).await;
        assert_eq!(status, StatusCode::OK, "{said}");
        self.disbursed(run).await;
    }

    /// Pays out an approved run.
    async fn disbursed(&self, run: Uuid) {
        let when = (OffsetDateTime::now_utc() + Duration::days(1)).format(&Rfc3339);
        let when = Some(json!({"scheduled_at": when.unwrap()}));
        let shop = &self.shop;
        let (status, said) = shop
            .call(&shop.token, "POST", run, "schedule-disbursement", when)
            .await;
        assert_eq!(status, StatusCode::CREATED, "{said}");
        for state in ["SUBMITTED_TO_BANK", "PAID"] {
            let state = Some(json!({"status": state}));
            shop.done(run, "disbursement/attest", state).await;
        }
    }

    /// Last month's run of the other company, its attendance closed.
    async fn elsewhere(&mut self) -> Uuid {
        self.run_of(self.group).await
    }

    /// Last month's run of `group`, its attendance closed.
    async fn run_of(&mut self, group: Uuid) -> Uuid {
        let own = std::mem::replace(&mut self.shop.group, group);
        let run = self.shop.run(self.month, last_of(self.month)).await;
        self.shop.group = own;
        self.close(run).await;
        run
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_hour_is_paid_in_full_by_the_run_its_person_moved_to(pool: PgPool) {
    let mut left = Left::new(pool).await;
    let first = left.run;
    assert_eq!(left.line(first).await, (true, Some(BASE + HOUR)));
    assert_eq!(left.receipts().await, 1);
    left.moved(left.entity, left.workplace).await;
    assert!(!left.line(first).await.0);
    assert_eq!(left.receipts().await, 0);
    let second = left.elsewhere().await;
    left.pay(second, 0, HOUR).await;
    left.paid(first).await;
    let (status, said) = left.approve(second).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(left.line(second).await, (true, Some(BASE + HOUR)));
}

/// The hour is before the exit no longer, so the run could not be approved for anybody.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_is_approved_for_the_others_once_someone_left_it(pool: PgPool) {
    let left = Left::new(pool).await;
    left.exited(Some(left.month - Duration::days(1))).await;
    assert!(!left.line(left.run).await.0);
    let (status, said) = left.approve(left.run).await;
    assert_eq!(status, StatusCode::OK, "{said}");
}

/// Their exit withdrawn, the hour counts again as it was itemized. The run asks about it once more,
/// and needs no other upload.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_hour_counts_again_when_its_person_is_back_on_the_run(pool: PgPool) {
    let left = Left::new(pool).await;
    left.exited(Some(left.month - Duration::days(1))).await;
    left.exited(None).await;
    left.answer_it(left.run, "CONFIRM").await;
    let (status, said) = left.approve(left.run).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    assert_eq!(left.line(left.run).await, (true, Some(BASE + HOUR)));
}

/// Paid by the other run meanwhile, it is asked about before the run they came back to is approved.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_hour_paid_elsewhere_meanwhile_is_not_paid_again(pool: PgPool) {
    let mut left = Left::new(pool).await;
    left.moved(left.entity, left.workplace).await;
    let second = left.elsewhere().await;
    left.pay(second, 0, HOUR).await;
    left.paid(second).await;
    left.moved(left.shop.w.entity, left.shop.w.workplaces[0])
        .await;
    assert!(left.line(left.run).await.0);
    left.answer_it(left.run, "CONFIRM").await;
    let (status, said) = left.approve(left.run).await;
    assert_eq!(status, StatusCode::CONFLICT, "{said}");
    assert!(said.to_string().contains("prior payment changed"), "{said}");
}

/// The run answered for an hour an earlier one had held back by paying it. It pays it no longer.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_held_hour_is_asked_about_again_once_its_person_left_the_run(pool: PgPool) {
    let left = Left::new(pool).await;
    let shop = &left.shop;
    let mut held = left.hour.clone();
    held["pay_components"] = json!(["OVERTIME"]);
    let question: String = sqlx::query_scalar(
        "WITH earlier AS (INSERT INTO payroll_draft_runs (org_id, period_start, period_end, source_label) \
           SELECT org_id, period_start, period_end, 'earlier' FROM payroll_draft_runs WHERE id = $1 RETURNING id) \
         INSERT INTO payroll_run_exceptions (org_id, run_id, employee_id, employee_display_name, kind, severity, summary_ko, \
           detail, carried_from_run_id) \
         SELECT $2, $1, $3, 'Employee', 'OVERTIME_ALLOWANCE', 'warn', 'held', $4, id FROM earlier RETURNING id::text",
    )
    .bind(left.run)
    .bind(shop.w.org)
    .bind(shop.w.people[0])
    .bind(json!({"attendance_holds": [held]}))
    .fetch_one(&shop.pool)
    .await
    .unwrap();
    left.answer(left.run, &question, "CONFIRM").await;
    left.exited(Some(left.month - Duration::days(1))).await;
    let asked = shop.asked(left.run).await;
    let again = asked.iter().any(|q| q.0 == question && q.2 == "OPEN");
    assert!(again, "{asked:?}");
    left.answer(left.run, &question, "HOLD").await;
    let (status, said) = left.approve(left.run).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    // The next run gets the question, though they are not on it, and is not held up by it.
    shop.close_early().await;
    let month = month_from_now(1);
    shop.on(last_of(month) + Duration::days(1)).await;
    let next = shop.run(month, last_of(month)).await;
    left.close(next).await;
    let (status, said) = left.upload(next, 0, 0).await;
    assert_eq!(status, StatusCode::OK, "{said}");
    left.answer_it(next, "HOLD").await;
    shop.done(next, "submit", None).await;
}

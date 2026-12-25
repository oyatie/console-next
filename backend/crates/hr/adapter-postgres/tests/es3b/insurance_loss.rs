// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whoever was reported to employment insurance is reported as left. Each loss follows the acquisition of its own
//! employment, and the exit case says the same as the list of filings.
use super::settlement::{group, settled};
use super::*;
use console_hr_adapter_postgres::cases::LifecycleCase;
use console_hr_adapter_postgres::statutory::{FilingQuery, FilingTask, RecordFiling};

/// The insurer, whether the list says the loss is due, and what the exit case says.
type Loss = (&'static str, bool, String);

fn losses_are(due: bool, item: &str) -> [Loss; 2] {
    ["EI", "IACI"].map(|insurer| (insurer, due, item.to_owned()))
}

impl Fixture {
    /// One start of an employment at `workplace`, with the event that opened it.
    async fn starts(&self, kind: &str, on: &str, entity: Uuid, workplace: Uuid) -> Uuid {
        let (org, employee, user, event) = (self.org, self.employee, self.user, Uuid::new_v4());
        let sql = format!(
            "UPDATE employees SET hire_date='{on}',hire_on='{on}',employment_status='ACTIVE' WHERE id='{employee}'; \
             INSERT INTO employee_lifecycle_events (org_id,id,employee_id,event_type,to_status,effective_date,comment,created_by,state) \
             VALUES ('{org}','{event}','{employee}','{kind}','ACTIVE','{on}','start','{user}','APPLIED')"
        );
        seed(&self.owner, org, sql).await;
        self.place_from(entity, workplace, on).await;
        event
    }

    /// Reports and confirms the exit, and closes its settlement so that a later one may follow.
    async fn leaves(&self, on: &str) -> Uuid {
        let report = json!({"employee_id":self.employee,"effective_exit_date":on,"site_manager_note":"resigned","exit_reason_code":"PERSONAL"});
        let report = serde_json::from_value(report).unwrap();
        let key = Uuid::new_v4().to_string();
        let case = self
            .hr
            .report_exit_case(self.principal.clone(), key, report)
            .await
            .unwrap()
            .1;
        let signoffs = json!({"signoffs":{"privacy_notice_ack":true,"korean_labor_law_ack":true,"payroll_cutoff_ack":true,"retirement_settlement_ack":true}});
        let signoffs = serde_json::from_value(signoffs).unwrap();
        let id = Uuid::parse_str(case["id"].as_str().unwrap()).unwrap();
        self.hr
            .confirm_exit_case(self.principal.clone(), None, id, signoffs)
            .await
            .unwrap();
        self.cases().await.last().unwrap().4.unwrap()
    }

    async fn settle(&self) {
        let sql = format!(
            "UPDATE employee_exit_cases SET status='SUBMITTED' WHERE employee_id='{}'",
            self.employee
        );
        seed(&self.owner, self.org, sql).await;
    }

    async fn filings(&self, event: Uuid) -> Vec<FilingTask> {
        let query = FilingQuery {
            event_id: Some(event),
            ..Default::default()
        };
        self.hr
            .insurance_filings(self.principal.clone(), query, register(self).await)
            .await
            .unwrap()
            .items
    }

    async fn files(&self, (event, kind, insurer): (Uuid, &str, &str)) {
        let version = self
            .filings(event)
            .await
            .iter()
            .find(|task| (task.kind.as_str(), task.insurer.as_str()) == (kind, insurer))
            .unwrap()
            .version;
        let mut body = json!({"expected_version":version,"action":"COMPLETE","completed_on":day(0),"receipt_number":"loss-001"});
        if kind == "ACQUIRE" {
            body["applicability_facts"] = json!({"monthly_hours":160,"weekly_hours":40,"continuous_months":2,"monthly_income_won":2_500_000,
                "daily":false,"foreign":false,"director_without_worker_status":false});
        } else {
            body["total_remuneration_won"] = json!(3_000_000);
            if insurer == "EI" {
                body["loss_code"] = json!("11");
            }
        }
        let body: RecordFiling = serde_json::from_value(body).unwrap();
        self.hr
            .record_insurance_filing(
                self.principal.clone(),
                (event, kind.into(), insurer.into()),
                Uuid::new_v4().to_string(),
                body,
                register(self).await,
            )
            .await
            .unwrap();
    }

    async fn exit_case(&self, event: Uuid) -> LifecycleCase {
        self.hr
            .employee_lifecycle_cases(self.principal.clone(), self.employee)
            .await
            .unwrap()
            .into_iter()
            .find(|case| case.kind == "EXIT" && case.trigger_id == Some(event))
            .unwrap()
    }

    async fn losses(&self, event: Uuid) -> [Loss; 2] {
        let (tasks, case) = (self.filings(event).await, self.exit_case(event).await);
        [("EI", "X11"), ("IACI", "X20")].map(|(insurer, key)| {
            let task = tasks
                .iter()
                .find(|t| t.kind == "LOSE" && t.insurer == insurer)
                .unwrap();
            let item = case.items.iter().find(|i| i.item_key == key).unwrap();
            let applies = serde_json::to_value(&task.applicability).unwrap();
            (insurer, applies["status"] == "APPLIES", item.status.clone())
        })
    }
}

/// A tenant that has been operating for years, with its first company.
async fn operating(pool: PgPool) -> (Fixture, Uuid, Uuid) {
    let f = fixture(pool, true).await;
    let since = format!(
        "UPDATE tenant_phase SET go_live_at='2020-01-01',go_live_by='{}',go_live_preview_digest=repeat('0',64) WHERE org_id='{}'",
        f.user, f.org
    );
    seed(&f.owner, f.org, since).await;
    let (entity, workplaces) = f.entity(1).await;
    (f, entity, workplaces[0])
}

async fn register(f: &Fixture) -> console_compliance_domain::statutory::StatutoryRegister {
    console_platform_db::statutory_read::load_statutory_register(
        &mut f.owner.acquire().await.unwrap(),
    )
    .await
    .unwrap()
}

/// The second employment's report settles the second loss and leaves the first one asking, and the other way round.
async fn each_loss_follows_its_own_report(f: &Fixture, starts: [Uuid; 2], ends: [Uuid; 2]) {
    let (asked, due) = (losses_are(false, "BLOCKED"), losses_are(true, "OPEN"));
    for end in ends {
        assert_eq!(f.losses(end).await, asked);
    }
    f.files((starts[1], "ACQUIRE", "EI")).await;
    assert_eq!(f.losses(ends[1]).await, due, "its own report");
    assert_eq!(
        f.losses(ends[0]).await,
        asked,
        "the later employment's report"
    );
    f.files((starts[0], "ACQUIRE", "EI")).await;
    assert_eq!(f.losses(ends[0]).await, due, "its own report");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_rehired_persons_losses_follow_the_reports_of_their_own_employments(pool: PgPool) {
    let (f, entity, workplace) = operating(pool).await;
    let hired = f.starts("ONBOARD", &day(-60), entity, workplace).await;
    let first = f.leaves(&day(-40)).await;
    f.settle().await;
    let rehired = f.starts("REHIRE", &day(-30), entity, workplace).await;
    let second = f.leaves(&day(-10)).await;
    each_loss_follows_its_own_report(&f, [hired, rehired], [first, second]).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_transferred_persons_losses_follow_the_reports_of_their_own_companies(pool: PgPool) {
    let (f, sending, workplace) = operating(pool).await;
    let (_, to) = f.entity(1).await;
    let hired = f.starts("ONBOARD", &day(-60), sending, workplace).await;
    let mut facts = settled();
    facts["consent_date"] = json!(day(-31));
    let moved = f.record(group(&day(-30), to[0], facts)).await.unwrap();
    let moved = Uuid::parse_str(moved["id"].as_str().unwrap()).unwrap();
    f.settle().await;
    let left = f.leaves(&day(-10)).await;
    each_loss_follows_its_own_report(&f, [hired, moved], [moved, left]).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_daily_worker_who_was_reported_as_insured_leaves_a_case_that_waits_for_the_loss(
    pool: PgPool,
) {
    let (f, entity, workplace) = operating(pool).await;
    let hired = f.starts("ONBOARD", &day(-60), entity, workplace).await;
    f.files((hired, "ACQUIRE", "EI")).await;
    let daily = format!(
        "INSERT INTO employee_employment_profiles (employee_id,org_id,employment_type,phone_e164,base_pay,idempotency_key,request_hash,created_by) \
         VALUES ('{}','{}','DAILY','+821012345678',0,'daily',repeat('a',64),'{}')",
        f.employee, f.org, f.user
    );
    seed(&f.owner, f.org, daily).await;
    let left = f.leaves(&day(-3)).await;
    assert_eq!(f.losses(left).await, losses_are(true, "OPEN"));

    // Everything else in the case is settled: only the two losses can hold it open.
    sqlx::query(
        "UPDATE lifecycle_case_items i SET blocks_close=false FROM lifecycle_cases c \
         WHERE c.id=i.case_id AND c.kind='EXIT' AND i.item_key NOT IN ('X11','X20') \
         AND i.status IN ('OPEN','PENDING_TRIGGER','BLOCKED')",
    )
    .execute(&f.owner)
    .await
    .unwrap();
    let case = f.exit_case(left).await.id;
    for insurer in ["EI", "IACI"] {
        let refused = f.hr.close_lifecycle_case(f.principal.clone(), case).await;
        assert_eq!(refused.unwrap_err().code, "lifecycle.refuse.close_blocked");
        f.files((left, "LOSE", insurer)).await;
    }
    let closed = f.hr.close_lifecycle_case(f.principal.clone(), case).await;
    assert_eq!(closed.unwrap().state, "CLOSED");
}

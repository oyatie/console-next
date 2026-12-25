// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whoever was reported to employment insurance is reported as left. Each loss follows the acquisition of its own
//! employment, and the exit case says the same as the list of filings.
use super::settlement::{group, settled};
use super::*;
use console_hr_adapter_postgres::cases::{CaseItem, LifecycleCase};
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

    async fn listed(&self, event: Uuid) -> Vec<String> {
        let tasks = self.filings(event).await;
        let mut listed: Vec<_> = tasks
            .iter()
            .map(|task| format!("{} {}", task.kind, task.insurer))
            .collect();
        listed.sort();
        listed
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
        let body = serde_json::from_value(body).unwrap();
        self.records((event, kind, insurer), body).await;
    }

    async fn records(&self, (event, kind, insurer): (Uuid, &str, &str), body: RecordFiling) {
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

    async fn works_as(&self, employment_type: &str) {
        let sql = format!(
            "INSERT INTO employee_employment_profiles (employee_id,org_id,employment_type,phone_e164,base_pay,idempotency_key,request_hash,created_by) \
             VALUES ('{}','{}','{employment_type}','+821012345678',0,'profile',repeat('a',64),'{}') \
             ON CONFLICT (employee_id) DO UPDATE SET employment_type=EXCLUDED.employment_type",
            self.employee, self.org, self.user
        );
        seed(&self.owner, self.org, sql).await;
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

    /// What became of the case's steps for the loss of `insurer`, the first one first.
    async fn steps(&self, event: Uuid, insurer: &str) -> Vec<String> {
        let case = self.exit_case(event).await;
        let steps = [
            ("NPS", "X9"),
            ("NHIS", "X10"),
            ("EI", "X11"),
            ("IACI", "X20"),
        ];
        let first = steps.iter().find(|(name, _)| *name == insurer).unwrap().1;
        let again =
            |i: &CaseItem| i.item_key.starts_with("AH") && i.insurer.as_deref() == Some(insurer);
        let mut steps: Vec<_> = case
            .items
            .iter()
            .filter(|i| i.item_key == first || again(i))
            .map(|i| (i.item_key.starts_with("AH"), &i.item_key, i.status.clone()))
            .collect();
        steps.sort();
        steps.into_iter().map(|(_, _, status)| status).collect()
    }

    /// Everything in the exit case but the two losses is settled: only they can hold it open.
    async fn settles_the_rest(&self) {
        sqlx::query(
            "UPDATE lifecycle_case_items i SET blocks_close=false FROM lifecycle_cases c \
             WHERE c.id=i.case_id AND c.kind='EXIT' AND i.item_key NOT IN ('X11','X20') \
             AND i.status IN ('OPEN','PENDING_TRIGGER','BLOCKED')",
        )
        .execute(&self.owner)
        .await
        .unwrap();
    }

    async fn closes(&self, case: Uuid) -> Result<String, &'static str> {
        let closed = self.hr.close_lifecycle_case(self.principal.clone(), case);
        closed.await.map(|case| case.state).map_err(|e| e.code)
    }

    async fn undoes(&self, target: (Uuid, &str, &str), version: i64) {
        let undo = json!({"expected_version":version,"action":"UNDO"});
        self.records(target, serde_json::from_value(undo).unwrap())
            .await;
    }

    /// The state as it is stored, before anybody opens the case again.
    async fn state(&self, case: Uuid) -> String {
        sqlx::query_scalar("SELECT state FROM lifecycle_cases WHERE id=$1")
            .bind(case)
            .fetch_one(&self.owner)
            .await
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
    f.works_as("DAILY").await;
    let left = f.leaves(&day(-3)).await;
    assert_eq!(f.losses(left).await, losses_are(true, "OPEN"));

    f.settles_the_rest().await;
    let case = f.exit_case(left).await.id;
    assert_eq!(f.closes(case).await, Err("lifecycle.refuse.close_blocked"));
    // One report to employment insurance serves both, in the list and in the case.
    f.files((left, "LOSE", "EI")).await;
    let covered = f.filings(left).await;
    let covered = covered.iter().find(|t| t.insurer == "IACI").unwrap();
    assert_eq!(
        (covered.kind.as_str(), covered.state.as_str()),
        ("LOSE", "COVERED")
    );
    assert_eq!(f.steps(left, "IACI").await, ["DONE_OBSERVED"]);
    assert_eq!(f.closes(case).await, Ok("CLOSED".into()));

    // Withdrawn, it is missing for both again.
    f.undoes((left, "LOSE", "EI"), 1).await;
    assert_eq!(f.state(case).await, "OPEN");
    for insurer in ["EI", "IACI"] {
        assert_eq!(f.steps(left, insurer).await, ["CORRECTION_NEEDED", "OPEN"]);
    }
}

/// The acquisition may be reported after the person has left, and even after the case is closed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_loss_that_is_due_later_comes_back_into_the_exit_case(pool: PgPool) {
    let (f, entity, workplace) = operating(pool).await;
    f.works_as("DAILY").await;
    let hired = f.starts("ONBOARD", &day(-60), entity, workplace).await;
    let left = f.leaves(&day(-3)).await;
    assert_eq!(f.losses(left).await, losses_are(false, "NOT_APPLICABLE"));
    f.settles_the_rest().await;
    let case = f.exit_case(left).await.id;
    assert_eq!(f.closes(case).await, Ok("CLOSED".into()));

    f.files((hired, "ACQUIRE", "EI")).await;
    assert_eq!(f.state(case).await, "OPEN");
    let reopened = f.exit_case(left).await;
    let back = |i: &&CaseItem| i.item_key.starts_with("AH");
    let back: Vec<_> = reopened.items.iter().filter(back).collect();
    assert_eq!(back.len(), 2);
    for step in back {
        assert!(step.due_date.is_some() && step.filing_obligation_id.is_some());
    }
    assert_eq!(f.closes(case).await, Err("lifecycle.refuse.close_blocked"));

    f.undoes((hired, "ACQUIRE", "EI"), 1).await;
    for insurer in ["EI", "IACI"] {
        let steps = f.steps(left, insurer).await;
        assert_eq!(steps, ["NOT_APPLICABLE", "NOT_APPLICABLE"]);
    }
    let versions = async || {
        let case = f.exit_case(left).await;
        case.items
            .iter()
            .map(|i| (i.id, i.version))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        versions().await,
        versions().await,
        "reading settles it once"
    );
    f.files((hired, "ACQUIRE", "EI")).await;
    for insurer in ["EI", "IACI"] {
        let steps = f.steps(left, insurer).await;
        assert_eq!(steps, ["NOT_APPLICABLE", "NOT_APPLICABLE", "OPEN"]);
    }
    f.files((left, "LOSE", "EI")).await;
    assert_eq!(f.closes(case).await, Ok("CLOSED".into()));
}

/// The list judges an earlier exit by what the person is today, so it asks for these losses. Nobody reported them as
/// insured then: the closed case stays closed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_later_employment_does_not_open_the_case_of_an_earlier_exit(pool: PgPool) {
    let (f, entity, workplace) = operating(pool).await;
    f.works_as("DAILY").await;
    f.starts("ONBOARD", &day(-60), entity, workplace).await;
    let left = f.leaves(&day(-40)).await;
    assert_eq!(f.losses(left).await, losses_are(false, "NOT_APPLICABLE"));
    f.settles_the_rest().await;
    let case = f.exit_case(left).await.id;
    assert_eq!(f.closes(case).await, Ok("CLOSED".into()));

    f.settle().await;
    f.works_as("REGULAR").await;
    f.starts("REHIRE", &day(-30), entity, workplace).await;
    assert_eq!(f.exit_case(left).await.state, "CLOSED");
    assert_eq!(f.steps(left, "EI").await, ["NOT_APPLICABLE"]);
}

/// Whoever works as a freelancer or is dispatched in is not insured through this company. What was reported while they
/// were employed stays in sight all the same, and its loss is due when they leave.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_freelancer_who_was_reported_as_insured_has_the_losses_of_that_report(pool: PgPool) {
    let (f, entity, workplace) = operating(pool).await;
    f.works_as("FREELANCE").await;
    let hired = f.starts("ONBOARD", &day(-60), entity, workplace).await;
    assert!(f.listed(hired).await.is_empty());

    f.works_as("REGULAR").await;
    f.files((hired, "ACQUIRE", "EI")).await;
    f.files((hired, "ACQUIRE", "NHIS")).await;
    f.works_as("FREELANCE").await;
    let left = f.leaves(&day(-3)).await;
    assert_eq!(f.listed(hired).await, ["ACQUIRE EI", "ACQUIRE NHIS"]);
    // The report to employment insurance covers accident insurance; the pension was never reported.
    assert_eq!(f.listed(left).await, ["LOSE EI", "LOSE IACI", "LOSE NHIS"]);
    assert_eq!(f.losses(left).await, losses_are(true, "OPEN"));
    assert_eq!(f.steps(left, "NPS").await, ["NOT_APPLICABLE"]);

    // A report withdrawn by mistake can be made again.
    f.undoes((hired, "ACQUIRE", "EI"), 1).await;
    assert_eq!(f.listed(left).await, ["LOSE NHIS"]);
    assert_eq!(f.steps(left, "EI").await, ["NOT_APPLICABLE"]);
    f.files((hired, "ACQUIRE", "EI")).await;
    assert_eq!(f.listed(left).await, ["LOSE EI", "LOSE IACI", "LOSE NHIS"]);
    assert_eq!(f.steps(left, "EI").await, ["NOT_APPLICABLE", "OPEN"]);
}

/// A step that came back finds its row of the template by the rule: one filing, one row.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_filing_has_one_row_in_each_template(pool: PgPool) {
    let shared: Vec<String> = sqlx::query_scalar(
        "SELECT template_key||' '||due_register_code FROM case_template_items WHERE kind='FIL' AND due_register_code IS NOT NULL \
         GROUP BY template_key,version,due_register_code HAVING count(*)>1",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert!(shared.is_empty(), "{shared:?}");
}

// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::expect_used, clippy::panic, clippy::unwrap_used)]
//! What a regular run costs the database from its creation to its payslips: no step sends a
//! statement for each person, and none reads the run again for each of its lines, whatever the
//! database's statistics know of the run. A run is new while it is worked on, so they know none
//! of it.

#[path = "support/run_scale_company.rs"]
mod company;
#[path = "support/statement_cost.rs"]
mod cost;
#[path = "support/toggled_harness.rs"]
mod harness;

use company::{DAYS_CLOSED, MONTHS_BEHIND, close_again, company, sql, two_years_behind};
use cost::{Cost, EXPLAINED};
use harness::{Harness, SyntheticAccounts, call};
use serde_json::{Value, json};
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;
use std::sync::Arc;
use tracing::instrument::WithSubscriber as _;
use uuid::Uuid;

const FEW: usize = 30;
const MANY: usize = 300;

type Step = (String, usize, f64);

/// What comes before each step that is measured.
#[derive(Clone, Copy, PartialEq)]
enum Before {
    Nothing,
    /// The same step, cut at its last entry.
    Cut,
    /// The database takes its statistics, as it does by itself within minutes.
    Analyze,
}

struct Costs<'a> {
    h: &'a Harness,
    rt: PgPool,
    before: Before,
    steps: Vec<Step>,
}

impl Costs<'_> {
    async fn step(&mut self, name: &str, token: &str, uri: &str, body: Option<Value>) -> Value {
        let method = if name.starts_with("read") {
            "GET"
        } else {
            "POST"
        };
        let vault = Arc::new(SyntheticAccounts);
        let toggles = ["payroll-exports"];
        let app = self.h.app_on(self.rt.clone(), &toggles, Some(vault));
        let uri = format!("/api/v1/payroll/runs{uri}");
        if self.before == Before::Analyze {
            sql(self.h, "ANALYZE".into()).await;
        }
        if self.before == Before::Cut && method == "POST" {
            let before = everything(self.h).await;
            sql(self.h, "CREATE TRIGGER cut BEFORE INSERT ON audit_events FOR EACH ROW WHEN (NEW.action LIKE 'payroll%') \
                         EXECUTE FUNCTION cut()".into()).await;
            let (status, answer) = call(&app, token, method, &uri, body.clone()).await;
            sql(self.h, "DROP TRIGGER cut ON audit_events".into()).await;
            assert!(status.is_server_error(), "{name}: {status} {answer}");
            let after = everything(self.h).await;
            let changed: Vec<_> = before.iter().zip(&after).filter(|(b, a)| b != a).collect();
            assert!(changed.is_empty(), "{name} left {changed:?}");
        }
        let cost = Cost::default();
        let (status, answer) = call(&app, token, method, &uri, body)
            .with_subscriber(cost.clone())
            .await;
        assert!(status.is_success(), "{name}: {status} {answer}");
        let (statements, rows) = cost.so_far();
        self.steps.push((name.to_owned(), statements, rows));
        answer
    }
}

/// Pays the group's October as the product does, step by step.
async fn pay(h: &Harness, tokens: &[String; 3], group: Uuid, before: Before) -> Vec<Step> {
    // A kind of event first met while nobody listens may be told to nobody after either.
    let _ = tracing::subscriber::set_global_default(Cost::default());
    let [maker, decider, clerk] = tokens;
    // A session's first request stores its own idle time.
    sql(
        h,
        "UPDATE auth_refresh_token_families SET idle_timeout_minutes = 30".into(),
    )
    .await;
    // One connection of the application: the plans come back on it.
    // rls-arming: ok the module is loaded as owner; every request runs as console_rt.
    let rt = PgPoolOptions::new()
        .max_connections(1)
        .after_connect(|connection, _| {
            Box::pin(async move {
                sqlx::raw_sql(EXPLAINED).execute(connection).await?;
                Ok(())
            })
        })
        .connect_with(h.pool.connect_options().as_ref().clone())
        .await
        .unwrap();
    let mut c = Costs {
        h,
        rt,
        before,
        steps: Vec::new(),
    };
    let wanted = json!({"pay_group_id": group, "kind": "REGULAR"});
    let run = c.step("create", maker, "", Some(wanted)).await["id"].clone();
    let p = format!("/{}", run.as_str().unwrap());
    c.step("read the new run", maker, &p, None).await;
    c.step(
        "read the close",
        maker,
        &format!("{p}/close-preflight"),
        None,
    )
    .await;
    c.step(
        "close attendance",
        maker,
        &format!("{p}/close-attendance"),
        Some(json!({"attest": true})),
    )
    .await;
    close_again(h).await;
    let people: Vec<Uuid> = sqlx::query_scalar(
        "SELECT employee_id FROM payroll_draft_lines WHERE run_id = $1::text::uuid",
    )
    .bind(run.as_str())
    .fetch_all(&h.pool)
    .await
    .unwrap();
    let sources: Vec<Value> = people.iter().map(|person| json!({
        "employee_id": person, "expected_revision": 0, "source_ref": "PAY",
        "payroll": {"monthly_gross_pay_won": 3_000_000, "base_pay_won": 3_000_000,
            "resident_monthly_annex": {"withholding_wage_won": 3_000_000, "family_count": 1, "children_8_to_20": 0,
                "election_percent": 100, "secondary_workplace": false, "local_discard_sub_ten_won": false},
            "employer_insurance": {"legal_entity_id": group, "workplace_id": group, "assessment_month": "2026-10",
                "evidence_ref": "AGENCY", "employment_stabilization": {"method": "PUBLISHED",
                    "assessment_base_won": 3_000_000, "employer_class": "BELOW150"}}}
    })).collect();
    c.step(
        "upload pay",
        maker,
        &format!("{p}/wage-sources"),
        Some(json!({"wage_sources": sources})),
    )
    .await;
    c.step("calculate", maker, &format!("{p}/calculate"), None)
        .await;
    let detail = c.step("read the calculated run", maker, &p, None).await;
    assert_eq!(
        detail["calculation"]["calculated_lines"],
        people.len(),
        "{}",
        detail["calculation"]
    );
    // Everyone's overtime is a question still.
    let seen = c
        .step("read it as a workplace's clerk", clerk, &p, None)
        .await;
    assert_eq!(seen["scope_limited"], true, "{seen}");
    assert_eq!(seen["exceptions_open"], people.len(), "{seen}");
    c.step(
        "read what needs attention",
        maker,
        &format!("{p}?attention_only=true"),
        None,
    )
    .await;
    let questions = c
        .step(
            "read the questions",
            maker,
            &format!("{p}/exceptions?limit=1"),
            None,
        )
        .await;
    assert_eq!(questions["open"], people.len(), "{questions}");
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM payroll_run_exceptions WHERE run_id = $1::text::uuid")
            .bind(run.as_str())
            .fetch_all(&h.pool)
            .await
            .unwrap();
    c.step(
        "answer the questions",
        maker,
        &format!("{p}/exceptions/resolve"),
        Some(json!({"exception_ids": ids, "action": "CONFIRM",
            "expected_version": questions["decision_version"]})),
    )
    .await;
    let submitted = c.step("submit", maker, &format!("{p}/submit"), None).await;
    c.step(
        "approve",
        decider,
        &format!("{p}/decision"),
        Some(json!({"decision": "APPROVE", "expected_version": submitted["decision_version"]})),
    )
    .await;
    c.step(
        "read the wage ledger",
        maker,
        &format!("{p}/wage-ledger?export_purpose=payout&format=csv"),
        None,
    )
    .await;
    c.step(
        "schedule the transfer",
        maker,
        &format!("{p}/schedule-disbursement"),
        Some(json!({"scheduled_at": "2099-10-30T09:00:00+09:00"})),
    )
    .await;
    c.step(
        "read the bank file",
        maker,
        &format!("{p}/bank-transfer-export?export_purpose=payout&format=csv"),
        None,
    )
    .await;
    for status in ["SUBMITTED_TO_BANK", "PAID"] {
        c.step(
            status,
            maker,
            &format!("{p}/disbursement/attest"),
            Some(json!({"status": status})),
        )
        .await;
    }
    let sent = c
        .step(
            "issue the payslips",
            maker,
            &format!("{p}/issue-payslips"),
            Some(json!({})),
        )
        .await;
    assert_eq!(sent["issued"], people.len(), "{sent}");
    c.step("read the paid run", maker, &p, None).await;
    c.steps
}

/// No step of the second run sends more statements than the first's, or puts more rows through them than `most`
/// makes of the first's.
fn assert_in_step(first: &[Step], second: &[Step], most: impl Fn(f64) -> f64) {
    let grown: Vec<String> = first
        .iter()
        .zip(second)
        .filter(|(a, b)| a.1 != b.1 || b.2 > most(a.2))
        .map(|(a, b)| {
            format!(
                "{}: {} -> {} statements, {} -> {} rows",
                a.0, a.1, b.1, a.2, b.2
            )
        })
        .collect();
    assert!(grown.is_empty(), "{}", grown.join("\n"));
}

/// The large run stands in tables that hold the small one's people too: as many times the rows as both have people
/// to its few.
fn as_many_more_as_people(rows: f64) -> f64 {
    rows * ((FEW + MANY) / FEW) as f64
}

/// A company's first runs: no table of the payroll has statistics yet.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_first_run_costs_no_more_for_each_person_as_it_grows(pool: PgPool) {
    let (h, tokens, [small, large]) = company(pool, [FEW, MANY]).await;
    sql(&h, "ANALYZE".into()).await;
    let few = pay(&h, &tokens, small, Before::Nothing).await;
    let many = pay(&h, &tokens, large, Before::Nothing).await;
    assert_in_step(&few, &many, as_many_more_as_people);
}

/// The statistics know the small employer's paid run only.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_the_statistics_do_not_know_costs_no_more_for_each_person_as_it_grows(pool: PgPool) {
    let (h, tokens, [small, large]) = company(pool, [FEW, MANY]).await;
    let few = pay(&h, &tokens, small, Before::Nothing).await;
    sql(&h, "ANALYZE".into()).await;
    let many = pay(&h, &tokens, large, Before::Nothing).await;
    assert_in_step(&few, &many, as_many_more_as_people);
    assert_read_before_close(&many);
}

/// The statistics are taken again before every step, so they know the run as far as it has come.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_the_statistics_know_costs_no_more_for_each_person_as_it_grows(pool: PgPool) {
    let (h, tokens, [small, large]) = company(pool, [FEW, MANY]).await;
    let few = pay(&h, &tokens, small, Before::Analyze).await;
    let many = pay(&h, &tokens, large, Before::Analyze).await;
    assert_in_step(&few, &many, as_many_more_as_people);
}

/// The read before the close asks for each person which days nobody recorded and how they are paid: the rows of its
/// plans are those of everyone's closed days about eight times. Finding each one's line or place among everybody's
/// would add several times more.
fn assert_read_before_close(many: &[Step]) {
    let days = ((FEW + MANY) * DAYS_CLOSED) as f64;
    let read = many.iter().find(|step| step.0 == "read the close").unwrap();
    assert!(read.2 < 9.5 * days, "{days} days closed, {read:?}");
}

/// Two employers of as many people, the second with two years behind it. A step of the first run may read everyone's
/// closed days about a dozen times over, one of the second a person's earlier months some times over: neither may read them
/// anew for each other person or month.
async fn years_behind_cost_no_more(pool: PgPool, sizes_known: bool) {
    let (h, tokens, [new, old]) = company(pool, [FEW, FEW]).await;
    let first = pay(&h, &tokens, new, Before::Nothing).await;
    let days = (2 * FEW * DAYS_CLOSED) as f64;
    let much: Vec<_> = first.iter().filter(|step| step.2 > 16.0 * days).collect();
    assert!(much.is_empty(), "{days} days closed, {much:?}");
    two_years_behind(&h, old).await;
    if sizes_known {
        sql(&h, "VACUUM".into()).await;
    }
    let later = pay(&h, &tokens, old, Before::Nothing).await;
    assert_in_step(&first, &later, |rows| {
        rows * 1.5 + (60 * MONTHS_BEHIND * FEW) as f64
    });
}

/// No statistics at all, as after a first import.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_costs_no_more_for_the_years_behind_it(pool: PgPool) {
    years_behind_cost_no_more(pool, false).await;
}

/// The database knows how large its tables are, but nothing of what they hold, as after a VACUUM without an ANALYZE.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_costs_no_more_for_the_years_behind_it_where_only_sizes_are_known(pool: PgPool) {
    years_behind_cost_no_more(pool, true).await;
}

/// What every table of the companies holds, as one mark each.
// rls-arming: ok owner reads the tables themselves, to compare them.
async fn everything(h: &Harness) -> Vec<(String, Option<String>)> {
    sqlx::query_as("SELECT * FROM everything() ORDER BY 1")
        .fetch_all(&h.pool)
        .await
        .unwrap()
}

/// The server's time limit cuts a step at the last thing each writes, its own audit entry: nothing of the step
/// is left but the note that it was asked for, and the same press afterwards goes through as if it were the first.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_step_cut_at_the_time_limit_leaves_the_run_as_it_was(pool: PgPool) {
    let (h, tokens, [group, _]) = company(pool, [3, 1]).await;
    sql(&h, "CREATE FUNCTION cut() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN \
               RAISE query_canceled USING MESSAGE = 'canceling statement due to statement timeout'; END $$; \
             CREATE FUNCTION everything() RETURNS TABLE (held text, mark text) LANGUAGE plpgsql AS $$ BEGIN \
               FOR held IN SELECT c.relname FROM pg_class c JOIN pg_attribute a ON a.attrelid = c.oid AND a.attname = 'org_id' \
                   WHERE c.relkind = 'r' AND c.relnamespace = 'public'::regnamespace \
                     AND c.relname NOT IN ('command_outcomes', 'audit_events', 'resource_changes') LOOP \
                 EXECUTE format('SELECT md5(string_agg(t::text, chr(10) ORDER BY t::text)) FROM %I t', held) INTO mark; \
                 RETURN NEXT; END LOOP; END $$;".into()).await;
    pay(&h, &tokens, group, Before::Cut).await;
}

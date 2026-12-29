// SPDX-License-Identifier: LicenseRef-Proprietary
//! The runs that pay the shop's people, and what they ask.
use super::shop::Shop;
use super::*;
use console_payroll_adapter_postgres::roster::materialise_roster_in_tx;
use time::Date;

/// Who a question is about, its status and its detail.
pub(super) type Question = (Uuid, String, Value);

impl Shop {
    /// Moves payroll's calendar to noon of `today`.
    pub(super) async fn on(&self, today: Date) {
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE OR REPLACE FUNCTION entity_today() RETURNS DATE LANGUAGE sql STABLE PARALLEL SAFE AS $$ SELECT DATE '{today}' $$; \
             ALTER TABLE payroll_line_calculations ALTER COLUMN created_at SET DEFAULT '{today} 12:00+09'"
        )))
        .execute(&self.pool)
        .await
        .unwrap();
    }

    pub(super) async fn run(&self, from: Date, to: Date) -> Uuid {
        self.run_over((from, to), to, (from, to)).await
    }

    /// Pays the wages of `wages` on `paid`, with the hours worked in `hours`.
    pub(super) async fn run_over(
        &self,
        wages: (Date, Date),
        paid: Date,
        hours: (Date, Date),
    ) -> Uuid {
        // rls-arming: ok owner seeds the run on its own dates; requests use console_rt.
        let run = sqlx::query_scalar("INSERT INTO payroll_draft_runs (org_id,pay_group_id,kind,attribution_month,pay_date,period_start,period_end,variable_period_start,variable_period_end,source_label) VALUES ($1,$2,'REGULAR',date_trunc('month',$4::date),$5,$3,$4,$6,$7,gen_random_uuid()::text) RETURNING id")
            .bind(self.w.org).bind(self.group).bind(wages.0).bind(wages.1).bind(paid).bind(hours.0).bind(hours.1).fetch_one(&self.pool).await.unwrap();
        let mut tx = self.pool.begin().await.unwrap();
        materialise_roster_in_tx(&mut tx, self.w.org, run, wages.0, wages.1)
            .await
            .unwrap();
        tx.commit().await.unwrap();
        run
    }

    pub(super) async fn call(
        &self,
        token: &str,
        method: &str,
        run: Uuid,
        what: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let path = format!("/api/v1/payroll/runs/{run}/{what}");
        send(&self.rt, &self.keys, method, &path, token, body).await
    }

    pub(super) async fn done(&self, run: Uuid, what: &str, body: Option<Value>) -> Value {
        let (status, read) = self.call(&self.token, "POST", run, what, body).await;
        assert_eq!(status, StatusCode::OK, "{what}: {read}");
        read
    }

    /// What the close says about days without a record: whether it warns, and its note.
    pub(super) async fn stated(&self, run: Uuid) -> Vec<(bool, String)> {
        let (status, read) = self
            .call(&self.token, "GET", run, "close-preflight", None)
            .await;
        assert_eq!(
            (status, &read["can_close"]),
            (StatusCode::OK, &json!(true)),
            "{read}"
        );
        let checks = read["checks"].as_array().unwrap().iter();
        checks
            .filter(|check| check["key"] == "unrecorded_days")
            .map(|check| {
                (
                    check["warn"].as_bool().unwrap(),
                    check["note"].as_str().unwrap().into(),
                )
            })
            .collect()
    }

    /// Closes the run's attendance and calculates it, or calculates it again at `revision`.
    pub(super) async fn calculate(&self, run: Uuid, revision: i64) {
        if revision == 0 {
            self.done(run, "close-attendance", Some(json!({"attest": true})))
                .await;
        }
        self.pay(run, revision, &self.w.people).await;
    }

    /// Gives the wages of `people`, which calculates the run at `revision`.
    pub(super) async fn pay(&self, run: Uuid, revision: i64, people: &[Uuid]) {
        let rows = people.iter().map(|who| json!({"employee_id": who, "source_ref": "HOURS", "expected_revision": revision,
            "payroll": {"monthly_gross_pay_won": 2_000_000, "base_pay_won": 2_000_000, "overtime_pay_won": 0,
                "nts_tax_row": {"table_version": "verified", "monthly_income_tax_won": 19_520, "local_income_tax_won": 1_950}},
            "reconciliation": {"imported_gross_won": 2_000_000, "items": []}})).collect::<Vec<_>>();
        self.done(run, "wage-sources", Some(json!({"wage_sources": rows})))
            .await;
    }

    /// The run as a reader of its questions sees it, sent back with an answer or a decision.
    pub(super) async fn version(&self, run: Uuid) -> Value {
        let (status, read) = self.call(&self.token, "GET", run, "exceptions", None).await;
        assert_eq!(status, StatusCode::OK, "{read}");
        read["decision_version"].clone()
    }

    /// The questions of a run: their ids, who they are about, their status and detail.
    pub(super) async fn asked(&self, run: Uuid) -> Vec<(String, Uuid, String, Value)> {
        let (status, read) = self.call(&self.token, "GET", run, "exceptions", None).await;
        assert_eq!(status, StatusCode::OK, "{read}");
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        let items = read["items"].as_array().unwrap().iter();
        items
            .map(|q| {
                (
                    text(&q["id"]),
                    text(&q["employee_id"]).parse().unwrap(),
                    text(&q["status"]),
                    q["detail"].clone(),
                )
            })
            .collect()
    }

    /// Asserts that these are the run's questions, whoever they are about, and gives their ids.
    pub(super) async fn asks(&self, run: Uuid, mut expected: Vec<Question>) -> Vec<String> {
        let mut asked = self.asked(run).await;
        let order = |status: &str, who: &Uuid| (status == "OPEN", *who);
        asked.sort_by_key(|(_, who, status, _)| order(status, who));
        expected.sort_by_key(|(who, status, _)| order(status, who));
        let ids = asked.iter().map(|q| q.0.clone()).collect();
        let found: Vec<Question> = asked.into_iter().map(|q| (q.1, q.2, q.3)).collect();
        assert_eq!(found, expected);
        ids
    }

    /// A question about `days`, each in the payroll month that counted them as zero, or in none
    /// where that is the run that asks.
    pub(super) fn about(
        &self,
        who: usize,
        status: &str,
        days: &[(Option<Date>, &[Date])],
    ) -> Question {
        let mut spans: Vec<(Option<Date>, Date, Date)> = Vec::new();
        for (month, day) in days
            .iter()
            .flat_map(|(month, days)| days.iter().map(move |day| (*month, *day)))
        {
            match spans.last_mut() {
                Some((of, _, to)) if *of == month && *to + Duration::days(1) == day => *to = day,
                _ => spans.push((month, day, day)),
            }
        }
        let spans: Vec<Value> = spans
            .iter()
            .map(|(month, from, to)| {
                let mut span = json!({"from": from.to_string(), "to": to.to_string(),
                    "scheduled_minutes": ((*to - *from).whole_days() + 1) * 480});
                if let Some(month) = month {
                    span["counted_in"] = json!(month.to_string()[..7]);
                }
                span
            })
            .collect();
        (
            self.w.people[who],
            status.into(),
            json!({ "uncounted_days": spans }),
        )
    }
}

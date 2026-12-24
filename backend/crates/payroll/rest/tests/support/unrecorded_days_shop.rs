// SPDX-License-Identifier: LicenseRef-Proprietary
//! Three people of one pay group, their attendance in its own store and the runs that pay them.
use super::*;
use console_attendance_application::CloseMonth;
use console_attendance_domain::schedule::DayKind;
use console_payroll_adapter_postgres::roster::materialise_roster_in_tx;
use time::Date;

pub(super) struct Shop {
    pub(super) w: attendance::World,
    pub(super) pool: PgPool,
    rt: PgPool,
    keys: Keys,
    pub(super) token: String,
    pub(super) decider: String,
    group: Uuid,
}

pub(super) fn month_from_now(count: i32) -> Date {
    let today = (OffsetDateTime::now_utc() + Duration::hours(9)).date();
    let month = i32::from(u8::from(today.month())) - 1 + count;
    let first = u8::try_from(month.rem_euclid(12) + 1).unwrap();
    Date::from_calendar_date(
        today.year() + month.div_euclid(12),
        first.try_into().unwrap(),
        1,
    )
    .unwrap()
}

pub(super) fn last_of(month: Date) -> Date {
    let days = month.month().length(month.year());
    month.replace_day(days).unwrap()
}

pub(super) fn paper() -> Evidence {
    Evidence {
        kind: EvidenceKind::PaperSheet,
        note: None,
        confirmer_employee_id: None,
    }
}

/// Everyone works Monday to Friday, 9 to 6. The first is paid by the hour whatever their profile
/// says, the second by the month and nothing is on record of how the third is paid.
pub(super) async fn shop(pool: PgPool) -> Shop {
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let w = attendance::world(pool.clone()).await;
    let hr = w.hr();
    let office = attendance::office("Office");
    let created = w
        .store
        .create_pattern(&hr, &attendance::key(), office)
        .await;
    let since = month_from_now(-3);
    let input = attendance::assign(Level::LegalEntity, w.entity, created.unwrap().0.id, since);
    let assigned = w
        .store
        .assign_schedule(&hr, &attendance::key(), input)
        .await;
    assigned.unwrap();
    let mut pay = format!(
        "INSERT INTO employee_contracts (org_id, employee_id, command_id, kind, start_date, wage_won, pay_unit, weekly_minutes, created_by) \
         VALUES ('{}', '{}', gen_random_uuid(), 'OPEN_ENDED', '{since}', 12000, 'HOURLY', 2400, '{}');",
        w.org, w.people[0], w.admin
    );
    for who in &w.people[..2] {
        pay.push_str(&format!(
            "INSERT INTO employee_employment_profiles (org_id, employee_id, employment_type, phone_e164, base_pay, base_pay_won, pay_unit, \
             idempotency_key, request_hash, created_by) VALUES ('{}', '{who}', 'REGULAR', '+821000000000', 3000000, 3000000, 'MONTHLY', \
             '{who}', repeat('0', 64), '{}');",
            w.org, w.admin
        ));
    }
    // The last known statutory rates go on, in whichever year this runs.
    pay.push_str(
        "UPDATE payroll_statutory_rates r SET effective_to_exclusive = NULL WHERE effective_to_exclusive = \
         (SELECT max(effective_to_exclusive) FROM payroll_statutory_rates m WHERE m.code = r.code);",
    );
    attendance::seed(&pool, pay).await;
    let group = sqlx::query_scalar("INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed) VALUES ($1,gen_random_uuid(),$2,'Everyone','{\"day\":25,\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}','{\"start_day\":\"FIRST\",\"month_offset\":0}','{\"start_day\":\"FIRST\",\"month_offset\":0}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY','HOURLY']) RETURNING id")
        .bind(w.org).bind(w.entity).fetch_one(&pool).await.unwrap();
    let keys = Keys::generate();
    let rt = runtime_role_pool(&pool).await;
    let mut tokens = Vec::new();
    for _ in 0..2 {
        let user = seed_user(&pool, org, "EXECUTIVE", None).await;
        pay_view::grant_manage(&pool, org, user, None).await;
        tokens.push(keys.token(&pool, user, org, "EXECUTIVE").await);
    }
    let (decider, token) = (tokens.remove(1), tokens.remove(0));
    Shop {
        w,
        pool,
        rt,
        keys,
        token,
        decider,
        group,
    }
}

impl Shop {
    /// The planned work days from `from` to `to`.
    pub(super) async fn work_days(&self, from: Date, to: Date) -> Vec<Date> {
        let mut found = Vec::new();
        let mut month = from.replace_day(1).unwrap();
        while month <= to {
            let text = month.to_string()[..7].to_owned();
            let read = self
                .w
                .store
                .person_month(&self.w.hr(), self.w.people[0], text)
                .await;
            let days = read.unwrap().days.into_iter();
            found.extend(
                days.filter(|d| (from..=to).contains(&d.date) && d.plan.kind == DayKind::Work)
                    .map(|d| d.date),
            );
            month = last_of(month) + Duration::days(1);
        }
        found
    }

    pub(super) async fn record(&self, who: Uuid, days: &[Date], value: &str) {
        self.record_over(None, who, days, value).await;
    }

    /// Records `days` in place of `base_entry_id`, a record that was voided.
    pub(super) async fn record_over(
        &self,
        base_entry_id: Option<Uuid>,
        who: Uuid,
        days: &[Date],
        value: &str,
    ) {
        let cells = days.iter().map(|&work_date| CellInput {
            employee_id: who,
            work_date,
            value: value.into(),
            long_span_confirmed: false,
            base_entry_id,
            hours: None,
            approves_minutes: 0,
        });
        let input = SaveInput {
            cells: cells.collect(),
            source: EntrySource::Manual,
            evidence: paper(),
        };
        let saved = self
            .w
            .store
            .save_entries(&self.w.hr(), &attendance::key(), input)
            .await;
        assert_eq!(usize::try_from(saved.unwrap().0.saved).unwrap(), days.len());
    }

    pub(super) async fn close_month(&self, month: Date) {
        let close = CloseMonth {
            month: month.to_string()[..7].into(),
            branch_scope: None,
            attest: true,
        };
        self.w.store.close_month(&self.w.hr(), close).await.unwrap();
    }

    /// Closes the next three months before they begin. The third person is on leave for all of
    /// them; attendance takes no record for a day that has not come, so nobody else has one.
    pub(super) async fn close_early(&self) {
        attendance::seed(&self.pool, format!(
            "INSERT INTO leave_requests (org_id,branch_id,requester_user_id,subject_employee_id,leave_type,days,start_date,end_date,status,decided_by,decided_at,charge_state,charge_review_reasons,charge_units) \
             VALUES ('{}','{}',gen_random_uuid(),'{}','annual',1,'{}','{}','approved','{}',statement_timestamp(),'legacy_unverified',ARRAY[]::TEXT[],1)",
            self.w.org, self.w.branches[1], self.w.people[2], month_from_now(1), last_of(month_from_now(3)), self.w.admin
        )).await;
        for count in 1..=3 {
            self.close_month(month_from_now(count)).await;
        }
    }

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
        // rls-arming: ok owner seeds the run on its own dates; requests use console_rt.
        let run = sqlx::query_scalar("INSERT INTO payroll_draft_runs (org_id,pay_group_id,kind,attribution_month,pay_date,period_start,period_end,variable_period_start,variable_period_end,source_label) VALUES ($1,$2,'REGULAR',date_trunc('month',$4::date),$4,$3,$4,$3,$4,gen_random_uuid()::text) RETURNING id")
            .bind(self.w.org).bind(self.group).bind(from).bind(to).fetch_one(&self.pool).await.unwrap();
        let mut tx = self.pool.begin().await.unwrap();
        materialise_roster_in_tx(&mut tx, self.w.org, run, from, to)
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
        let rows = self.w.people.map(|who| json!({"employee_id": who, "source_ref": "HOURS", "expected_revision": revision,
            "payroll": {"monthly_gross_pay_won": 2_000_000, "base_pay_won": 2_000_000, "overtime_pay_won": 0,
                "nts_tax_row": {"table_version": "verified", "monthly_income_tax_won": 19_520, "local_income_tax_won": 1_950}},
            "reconciliation": {"imported_gross_won": 2_000_000, "items": []}}));
        self.done(run, "wage-sources", Some(json!({"wage_sources": rows})))
            .await;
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

    /// Asserts that the run asks about the first person's `days` and nothing else.
    pub(super) async fn asks(&self, run: Uuid, status: &str, days: &[Date]) -> String {
        let mut spans: Vec<(Date, Date)> = Vec::new();
        for &day in days {
            match spans.last_mut() {
                Some((_, to)) if *to + Duration::days(1) == day => *to = day,
                _ => spans.push((day, day)),
            }
        }
        let spans: Vec<Value> = spans
            .iter()
            .map(|(from, to)| {
                json!({"from": from.to_string(), "to": to.to_string(),
                "scheduled_minutes": ((*to - *from).whole_days() + 1) * 480})
            })
            .collect();
        let mut asked = self.asked(run).await;
        assert_eq!(asked.len(), 1, "{asked:?}");
        let (id, who, found, detail) = asked.remove(0);
        assert_eq!((who, found.as_str()), (self.w.people[0], status));
        assert_eq!(detail, json!({ "uncounted_days": spans }));
        id
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! Employers, people and runs, with the requests that pay them.
use super::*;
use console_kernel_core::KernelError;
use console_payroll_adapter_postgres::roster::materialise_roster_in_tx;
use console_payroll_domain::pay_groups::run_schedule::derive_schedule;
use console_payroll_domain::pay_groups::{NonBusinessDay, PayDateRule, PayDay};

pub(super) struct Shop {
    pub(super) pool: PgPool,
    pub(super) rt: PgPool,
    pub(super) keys: Keys,
    pub(super) actor: UserId,
    pub(super) token: String,
    pub(super) org: OrgId,
}

/// A legal entity with one workplace.
#[derive(Clone, Copy)]
pub(super) struct Site {
    pub(super) entity: Uuid,
    pub(super) workplace: Uuid,
}

pub(super) struct Person {
    pub(super) employee: Uuid,
    pub(super) token: String,
}

pub(super) struct Run {
    pub(super) id: Uuid,
    pub(super) pay_date: Date,
    pub(super) period: (Date, Date),
    pub(super) site: Site,
}

pub(super) async fn shop(pool: PgPool) -> Shop {
    let keys = Keys::generate();
    let org = OrgId::one();
    seed_org(&pool, org).await;
    let actor = seed_user(&pool, org, "EXECUTIVE", None).await;
    pay_view::grant_manage(&pool, org, actor, None).await;
    let token = keys.token(&pool, actor, org, "EXECUTIVE").await;
    let rt = runtime_role_pool(&pool).await;
    Shop {
        pool,
        rt,
        keys,
        actor,
        token,
        org,
    }
}

impl Shop {
    pub(super) async fn site(&self) -> Site {
        // rls-arming: ok owner seeds the employer; requests use console_rt.
        let entity: Uuid = sqlx::query_scalar("INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ($1,gen_random_uuid(),true,'MIGRATION') RETURNING id")
            .bind(self.org.as_uuid()).fetch_one(&self.pool).await.unwrap();
        // rls-arming: ok owner seeds the workplace of that employer.
        let workplace: Uuid = sqlx::query_scalar("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES ($1,gen_random_uuid(),$2,true,'MIGRATION') RETURNING id")
            .bind(self.org.as_uuid()).bind(entity).fetch_one(&self.pool).await.unwrap();
        Site { entity, workplace }
    }

    pub(super) async fn person(&self, site: Site, hired: Date, left: Option<Date>) -> Person {
        let employee = seed_employee(&self.pool, self.org, "Alice").await;
        let status = if left.is_some() { "EXITED" } else { "ACTIVE" };
        // rls-arming: ok owner seeds the employment the roster reads.
        sqlx::query("UPDATE employees SET hire_on=$2,exit_on=$3,employment_status=$4 WHERE id=$1")
            .bind(employee)
            .bind(hired)
            .bind(left)
            .bind(status)
            .execute(&self.pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,valid_to,cause,command_id) VALUES ($1,$2,$3,$4,$5,$6,'MIGRATION',gen_random_uuid())")
            .bind(self.org.as_uuid()).bind(employee).bind(site.entity).bind(site.workplace)
            .bind(hired).bind(left.and_then(Date::next_day)).execute(&self.pool).await.unwrap();
        let user = seed_user(&self.pool, self.org, "MEMBER", Some(employee)).await;
        let token = self.keys.token(&self.pool, user, self.org, "MEMBER").await;
        Person { employee, token }
    }

    pub(super) async fn group(&self, site: Site) -> Uuid {
        // rls-arming: ok owner seeds the pay group; each run below states the periods it reads.
        sqlx::query_scalar("INSERT INTO pay_groups (org_id,id,legal_entity_id,name,pay_date_rule,base_period,variable_period,proration,channel,sensitive,pay_basis_allowed) VALUES ($1,gen_random_uuid(),$2,'Pay '||gen_random_uuid(),'{\"day\":\"LAST_DAY\",\"month_offset\":0,\"non_business_day\":\"PREVIOUS\"}','{\"start_day\":\"FIRST\",\"month_offset\":0}','{\"start_day\":16,\"month_offset\":-1}','CALENDAR_DAYS','ATTESTATION_ONLY',false,ARRAY['MONTHLY']) RETURNING id")
            .bind(self.org.as_uuid()).bind(site.entity).fetch_one(&self.pool).await.unwrap()
    }

    /// Puts the person in a pay group from `since`, up to `until` when they leave it again.
    pub(super) async fn assign(
        &self,
        person: &Person,
        group: Uuid,
        since: Date,
        until: Option<Date>,
    ) {
        // rls-arming: ok owner seeds the membership the roster reads.
        sqlx::query("INSERT INTO employee_pay_group_assignments (org_id,employee_id,pay_group_id,effective_from,effective_to_exclusive) VALUES ($1,$2,$3,$4,$5)")
            .bind(self.org.as_uuid()).bind(person.employee).bind(group).bind(since).bind(until)
            .execute(&self.pool).await.unwrap();
    }

    /// The group's run of `month`, on the dates its rules derive, past attendance close.
    pub(super) async fn run(
        &self,
        site: Site,
        group: Uuid,
        month: Date,
        base: PeriodRule,
        day: u8,
    ) -> Run {
        let run = self.open_run(site, group, month, base, day).await;
        self.close(&run).await;
        run
    }

    /// The same run while its attendance is still open, listing whoever belongs on it now.
    pub(super) async fn open_run(
        &self,
        site: Site,
        group: Uuid,
        month: Date,
        base: PeriodRule,
        day: u8,
    ) -> Run {
        let pay = PayDateRule {
            day: PayDay::Day(day),
            month_offset: 0,
            non_business_day: NonBusinessDay::Previous,
        };
        let weekday =
            |date: Date| Ok::<_, KernelError>(date.weekday().number_days_from_monday() < 5);
        let dates = derive_schedule(month, pay, base, base, weekday).unwrap();
        let period = (dates.base_start, dates.base_end);
        // rls-arming: ok owner seeds the run past attendance close.
        let id: Uuid = sqlx::query_scalar("INSERT INTO payroll_draft_runs (org_id,pay_group_id,kind,attribution_month,pay_date,period_start,period_end,variable_period_start,variable_period_end,source_label) VALUES ($1,$2,'REGULAR',$3,$4,$5,$6,$5,$6,gen_random_uuid()::text) RETURNING id")
            .bind(self.org.as_uuid()).bind(group).bind(month).bind(dates.pay_date).bind(period.0).bind(period.1)
            .fetch_one(&self.pool).await.unwrap();
        let run = Run {
            id,
            pay_date: dates.pay_date,
            period,
            site,
        };
        let mut tx = self.pool.begin().await.unwrap();
        self.list(&mut tx, &run).await;
        tx.commit().await.unwrap();
        run
    }

    async fn list(&self, tx: &mut sqlx::Transaction<'_, sqlx::Postgres>, run: &Run) {
        let (from, to) = run.period;
        materialise_roster_in_tx(tx, *self.org.as_uuid(), run.id, from, to)
            .await
            .unwrap();
    }

    /// Stands in for the attendance close, which lists the group's people once more.
    pub(super) async fn close(&self, run: &Run) {
        let mut tx = self.pool.begin().await.unwrap();
        self.list(&mut tx, run).await;
        // rls-arming: ok owner stands in for the close.
        sqlx::query("UPDATE payroll_draft_runs SET status='ATTENDANCE_CLOSED' WHERE id=$1")
            .bind(run.id)
            .execute(tx.as_mut())
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }

    pub(super) async fn listed(&self, run: &Run) -> Vec<Uuid> {
        sqlx::query_scalar("SELECT employee_id FROM payroll_draft_lines WHERE run_id=$1 AND calculation_status<>'VOID'")
            .bind(run.id)
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }

    /// 3,000,000 won for each of `people`, with the employer's premium assessed in `month`.
    pub(super) async fn pay(&self, run: &Run, people: &[Uuid], month: &str) -> (StatusCode, Value) {
        let rows: Vec<Value> = people.iter().map(|employee| {
            json!({"employee_id": employee, "expected_revision": 0, "source_ref": "PAY",
            "payroll": {"monthly_gross_pay_won": 3_000_000, "base_pay_won": 3_000_000,
                "resident_monthly_annex": {"withholding_wage_won": 3_000_000, "family_count": 1,
                    "children_8_to_20": 0, "election_percent": 100, "secondary_workplace": false,
                    "local_discard_sub_ten_won": false},
                "employer_insurance": {"legal_entity_id": run.site.entity, "workplace_id": run.site.workplace,
                    "assessment_month": month, "evidence_ref": "AGENCY",
                    "employment_stabilization": {"method": "PUBLISHED",
                        "assessment_base_won": 3_000_000, "employer_class": "BELOW150"}}}})
        }).collect();
        let path = format!("/api/v1/payroll/runs/{}/wage-sources", run.id);
        let body = Some(json!({ "wage_sources": rows }));
        send(&self.rt, &self.keys, "POST", &path, &self.token, body).await
    }

    pub(super) async fn issue(&self, run: &Run) {
        // rls-arming: ok owner stands in for the approval and the transfer.
        sqlx::query("UPDATE payroll_draft_runs SET status='PAID' WHERE id=$1")
            .bind(run.id)
            .execute(&self.pool)
            .await
            .unwrap();
        let path = format!("/api/v1/payroll/runs/{}/issue-payslips", run.id);
        let (status, issued) = send(&self.rt, &self.keys, "POST", &path, &self.token, None).await;
        assert_eq!(status, StatusCode::OK, "{issued}");
    }

    /// What the person sees as their pay of `year`: the total and the payslips it adds up.
    pub(super) async fn year(&self, person: &Person, year: i32) -> (i64, Vec<String>) {
        let path = format!("/api/v1/payroll/payslips/me/annual?year={year}");
        let (status, read) = send(&self.rt, &self.keys, "GET", &path, &person.token, None).await;
        assert_eq!(status, StatusCode::OK, "{read}");
        assert_eq!(read["unresolved_count"], 0, "{read}");
        let Some(employer) = read["employers"].as_array().unwrap().first() else {
            return (0, Vec::new());
        };
        let receipts = employer["receipts"].as_array().unwrap();
        let months = receipts
            .iter()
            .map(|r| r["month"].as_str().unwrap().to_owned());
        (
            employer["amounts"]["gross_won"].as_i64().unwrap(),
            months.collect(),
        )
    }
}

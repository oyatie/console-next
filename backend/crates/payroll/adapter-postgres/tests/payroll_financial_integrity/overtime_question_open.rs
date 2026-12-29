// SPDX-License-Identifier: LicenseRef-Proprietary
//! An overtime question whose figure is gone must stay answerable.
use super::fixture::{seed_employee, seed_line, seed_org_and_actor, seed_run};
use super::pension_not_insured::dates;
use console_payroll_adapter_postgres::PgPayrollError;
use console_payroll_adapter_postgres::approval_steps::load_payroll_decision_version_in_tx;
use console_payroll_adapter_postgres::lifecycle::not_insured::wish_in_tx;
use console_payroll_adapter_postgres::lifecycle::overtime::Reconciliation;
use console_payroll_adapter_postgres::lifecycle::wage_sources::{
    WageFigures, WageSourceRow, Withholding, record_wage_sources_in_tx,
};
use console_payroll_adapter_postgres::lifecycle::{
    LifecycleError, calculate_run_in_tx, resolve_exceptions_in_tx, submit_run_in_tx,
};
use console_platform_db::with_org_conn;
use console_platform_test_support::runtime_role_pool;
use sqlx::PgPool;
use uuid::Uuid;

const GROSS: i64 = 3_200_000;

/// A pay of 3,200,000 won as a register states it.
pub fn pay(who: Uuid, revision: i32, overtime: i64, itemized: bool) -> WageSourceRow {
    WageSourceRow {
        employee_id: who,
        employee_number: None,
        expected_revision: revision,
        source_ref: format!("register {revision}"),
        payroll: WageFigures {
            monthly_gross_pay_won: Some(GROSS),
            earnings: None,
            expected_register: None,
            base_pay_won: Some(3_000_000),
            overtime_pay_won: Some(overtime),
            meal_allowance_won: None,
            taxable_won: None,
            pension_standard_monthly_income_won: None,
            nts_tax_row: Some(Withholding {
                table_version: "2026-06".into(),
                monthly_income_tax_won: 74_350,
                local_income_tax_won: 7_430,
                certified_taxable_won: None,
            }),
            resident_monthly_annex: None,
            employer_insurance: None,
        },
        reconciliation: itemized.then(|| Reconciliation {
            imported_gross_won: GROSS,
            items: vec![],
        }),
    }
}

pub struct Desk {
    pub owner: PgPool,
    rt: PgPool,
    org: console_kernel_core::OrgId,
    actor: Uuid,
    pub employee: Uuid,
}

impl Desk {
    /// A closed run with one person who has no recorded hours.
    pub async fn new(pool: &PgPool) -> (Self, Uuid) {
        let ctx = seed_org_and_actor(pool, "overtime-question").await;
        let employee = seed_employee(pool, ctx.org, "E-01", "Alice").await;
        let run = seed_run(pool, ctx.org, "June", "ATTENDANCE_CLOSED").await;
        seed_line(pool, &ctx, run, employee, "Alice", true, &[]).await;
        let desk = Self {
            owner: pool.clone(),
            rt: runtime_role_pool(pool).await,
            org: ctx.org,
            actor: ctx.actor,
            employee,
        };
        (desk, run)
    }

    /// The next month's run of the same group, with `who` on it.
    pub async fn next(&self, run: Uuid, who: Uuid) -> Uuid {
        let next: Uuid = sqlx::query_scalar(
            "INSERT INTO payroll_draft_runs (org_id, pay_group_id, kind, attribution_month, pay_date, period_start, \
               period_end, variable_period_start, variable_period_end, source_label, status) \
             SELECT org_id, pay_group_id, kind, period_end + 1, period_end + 24, period_end + 1, m.last, period_end + 1, \
               m.last, source_label || '+', 'ATTENDANCE_CLOSED' FROM payroll_draft_runs, \
               LATERAL (SELECT (period_end + 1 + interval '1 month')::date - 1 AS last) m WHERE id = $1 RETURNING id",
        )
        .bind(run)
        .fetch_one(&self.owner)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, \
               employee_display_name, employee_company, gross_pay_source_present, nts_tax_row_status, legal_entity_id, workplace_id) \
             SELECT org_id, $2, $3, $3::text, 'July', 'Acme', true, 'VERIFIED_SOURCE_ROW', legal_entity_id, workplace_id \
             FROM payroll_draft_lines WHERE run_id = $1 LIMIT 1",
        )
        .bind(run)
        .bind(next)
        .bind(who)
        .execute(&self.owner)
        .await
        .unwrap();
        next
    }

    /// The same month's run of another company, with the desk's person on it.
    pub async fn elsewhere(&self, run: Uuid) -> Uuid {
        let other = seed_run(&self.owner, self.org, "Elsewhere", "ATTENDANCE_CLOSED").await;
        sqlx::query(
            "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, \
               employee_display_name, employee_company, gross_pay_source_present, nts_tax_row_status) \
             SELECT org_id, $2, employee_id, employee_source_key, employee_display_name, employee_company, true, \
               nts_tax_row_status FROM payroll_draft_lines WHERE run_id = $1 AND employee_id = $3",
        )
        .bind(run)
        .bind(other)
        .bind(self.employee)
        .execute(&self.owner)
        .await
        .unwrap();
        other
    }

    /// Somebody else on the run.
    pub async fn join(&self, run: Uuid, name: &str) -> Uuid {
        let who = seed_employee(&self.owner, self.org, name, name).await;
        self.place(run, who, name).await;
        who
    }

    pub async fn place(&self, run: Uuid, who: Uuid, name: &str) {
        sqlx::query(
            "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, \
               employee_display_name, employee_company, gross_pay_source_present, nts_tax_row_status, legal_entity_id, workplace_id) \
             SELECT org_id, run_id, $2, $2::text, $3, 'Acme', true, 'VERIFIED_SOURCE_ROW', legal_entity_id, workplace_id \
             FROM payroll_draft_lines WHERE run_id = $1 LIMIT 1",
        )
        .bind(run)
        .bind(who)
        .bind(name)
        .execute(&self.owner)
        .await
        .unwrap();
    }

    async fn upload(&self, run: Uuid, who: Uuid, revision: i32, overtime: i64, itemized: bool) {
        self.record(run, pay(who, revision, overtime, itemized))
            .await;
    }

    pub async fn record(&self, run: Uuid, row: WageSourceRow) {
        let actor = self.actor;
        with_org_conn::<_, (), PgPayrollError>(&self.rt, self.org, move |tx| {
            Box::pin(async move {
                record_wage_sources_in_tx(tx, run, actor, &[row]).await?;
                Ok(())
            })
        })
        .await
        .unwrap();
    }

    pub async fn calculate(&self, run: Uuid) {
        with_org_conn::<_, (), PgPayrollError>(&self.rt, self.org, move |tx| {
            Box::pin(async move {
                calculate_run_in_tx(tx, run).await?;
                Ok(())
            })
        })
        .await
        .unwrap();
    }

    /// Notes whether `who` pays a pension they do not owe.
    pub async fn wish(&self, run: Uuid, who: Uuid, wished: bool) -> Result<(), String> {
        with_org_conn::<_, _, PgPayrollError>(&self.rt, self.org, move |tx| {
            Box::pin(async move { Ok(wish_in_tx(tx, run, &[who], wished).await) })
        })
        .await
        .unwrap()
        .map_err(|refused| refused.to_string())
    }

    /// The run's one question: its status and whether it asks for the overtime by item.
    async fn question(&self, run: Uuid) -> (Uuid, String, Option<bool>) {
        sqlx::query_as(
            "SELECT id, status, (detail->>'requires_itemization')::boolean FROM payroll_run_exceptions \
             WHERE run_id = $1 AND kind = 'OVERTIME_ALLOWANCE'",
        )
        .bind(run)
        .fetch_one(&self.owner)
        .await
        .unwrap()
    }

    async fn answer(&self, run: Uuid, action: &'static str) -> Result<(), String> {
        let (id, ..) = self.question(run).await;
        self.resolve(run, id, action, "Agreed").await
    }

    pub async fn resolve(
        &self,
        run: Uuid,
        id: Uuid,
        action: &'static str,
        reason: &'static str,
    ) -> Result<(), String> {
        self.resolve_all(run, vec![id], action, reason).await
    }

    pub async fn resolve_all(
        &self,
        run: Uuid,
        ids: Vec<Uuid>,
        action: &'static str,
        reason: impl Into<Option<&'static str>>,
    ) -> Result<(), String> {
        let (org, actor, reason) = (*self.org.as_uuid(), self.actor, reason.into());
        with_org_conn::<_, _, PgPayrollError>(&self.rt, self.org, move |tx| {
            Box::pin(async move {
                let version = load_payroll_decision_version_in_tx(tx, org, run)
                    .await?
                    .unwrap();
                resolve_exceptions_in_tx(tx, run, ids, actor, action, reason, &version).await?;
                Ok(())
            })
        })
        .await
        .map_err(|error| error.to_string())
    }

    pub async fn submit(&self, run: Uuid) -> Result<(), String> {
        let actor = self.actor;
        with_org_conn::<_, _, PgPayrollError>(&self.rt, self.org, move |tx| {
            Box::pin(async move { Ok(submit_run_in_tx(tx, run, actor).await.map(|_| ())) })
        })
        .await
        .unwrap()
        .map_err(|error: LifecycleError| error.to_string())
    }
}

/// The register paid overtime it did not itemize, and was then corrected to none.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_register_corrected_to_no_overtime_leaves_an_answerable_question(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    dates(&pool, desk.employee, Some("1990-01-01"), None).await;
    desk.upload(run, desk.employee, 0, 100_000, false).await;
    desk.calculate(run).await;
    let (_, status, itemize) = desk.question(run).await;
    assert_eq!((status.as_str(), itemize), ("OPEN", Some(true)));
    assert!(desk.answer(run, "CONFIRM").await.is_err());
    desk.upload(run, desk.employee, 1, 0, false).await;
    desk.calculate(run).await;
    assert_eq!(desk.answer(run, "CONFIRM").await, Ok(()));
    assert_eq!(desk.submit(run).await, Ok(()));
}

/// What payroll can do without the change: state the pay before overtime, and no overtime.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn stating_the_pay_before_overtime_answers_the_question(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    dates(&pool, desk.employee, Some("1990-01-01"), None).await;
    desk.upload(run, desk.employee, 0, 100_000, false).await;
    desk.calculate(run).await;
    desk.upload(run, desk.employee, 1, 0, false).await;
    desk.calculate(run).await;
    desk.upload(run, desk.employee, 2, 0, true).await;
    desk.calculate(run).await;
    assert_eq!(desk.answer(run, "CONFIRM").await, Ok(()));
    assert_eq!(desk.submit(run).await, Ok(()));
}

/// A question held after its overtime was itemized comes to the next run, whose own register
/// pays no overtime.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_question_held_after_itemizing_is_answerable_on_the_next_run(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    dates(&pool, desk.employee, Some("1990-01-01"), None).await;
    desk.upload(run, desk.employee, 0, 100_000, false).await;
    desk.calculate(run).await;
    desk.upload(run, desk.employee, 1, 0, true).await;
    desk.calculate(run).await;
    assert_eq!(desk.answer(run, "HOLD").await, Ok(()));
    let next = desk.next(run, desk.employee).await;
    desk.upload(next, desk.employee, 0, 0, false).await;
    desk.calculate(next).await;
    assert_eq!(desk.answer(next, "CONFIRM").await, Ok(()));
    assert_eq!(desk.submit(next).await, Ok(()));
}

/// Held disputed time of somebody who is not on the next run.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn disputed_time_of_somebody_not_on_the_next_run_is_answerable(pool: PgPool) {
    let (desk, run) = Desk::new(&pool).await;
    desk.upload(run, desk.employee, 0, 0, true).await;
    desk.calculate(run).await;
    sqlx::query(
        "INSERT INTO payroll_run_exceptions (org_id, run_id, line_id, employee_id, employee_display_name, kind, \
           severity, summary_ko, detail, status, resolved_by, resolved_at, resolved_reason) \
         SELECT org_id, run_id, id, employee_id, employee_display_name, 'OVERTIME_ALLOWANCE', 'warn', 'disputed', \
           jsonb_build_object('attendance_holds', jsonb_build_array(jsonb_build_object('employee_id', employee_id, \
             'work_date', '2026-06-02', 'from_minutes', 1080, 'to_minutes', 1140, 'entry_id', gen_random_uuid()))), \
           'HELD', $2, now(), 'next payroll' FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(run)
    .bind(desk.actor)
    .execute(&pool)
    .await
    .unwrap();
    let stays = seed_employee(&pool, desk.org, "E-02", "Brook").await;
    dates(&pool, stays, Some("1990-01-01"), None).await;
    let next = desk.next(run, stays).await;
    desk.upload(next, stays, 0, 0, false).await;
    desk.calculate(next).await;
    // Nobody can state pay for them here, and the time stays in dispute.
    let refused = desk.answer(next, "CONFIRM").await.unwrap_err();
    assert!(refused.contains("a verified settlement"), "{refused}");
    assert_eq!(desk.answer(next, "HOLD").await, Ok(()));
    assert_eq!(desk.submit(next).await, Ok(()));
}

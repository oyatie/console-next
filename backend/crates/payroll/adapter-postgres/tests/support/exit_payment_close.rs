// SPDX-License-Identifier: LicenseRef-Proprietary
//! A final-pay settlement and a close of the last day's roster never run at the same moment.
use super::*;
use console_kernel_core::KernelError;
use console_payroll_adapter_postgres::PgPayrollError;
use console_payroll_adapter_postgres::pay_groups::membership::AssignMembership;
use console_payroll_adapter_postgres::roster::materialise_roster_in_tx;
use console_platform_test_support::overlap::overlap;
use std::future::ready;
use time::Date;

/// The run of the last day's period is attributed to the month its group's rules give, up to a
/// month either side, so a close of any of them waits until the settlement is committed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_waits_for_a_settlement_of_its_roster(pool: PgPool) {
    let f = leaver(&pool, "exit-close", None).await;
    let mut runs = Vec::new();
    for month in ["2026-10-01", "2026-11-01", "2026-12-01"] {
        // rls-arming: ok owner creates the regular runs before the runtime submit.
        let run: Uuid = sqlx::query_scalar(
            "INSERT INTO payroll_draft_runs (org_id, kind, pay_group_id, attribution_month, pay_date, period_start, period_end, \
               variable_period_start, variable_period_end, source_label, status, created_by) \
             SELECT g.org_id, 'REGULAR', g.id, $2::date, '2026-12-31', '2026-10-16', '2026-11-15', '2026-10-16', '2026-11-15', \
               $2, 'STAGED', $3 FROM pay_groups g WHERE g.org_id = $1 RETURNING id",
        )
        .bind(f.org.as_uuid())
        .bind(month)
        .bind(f.verifier.as_uuid())
        .fetch_one(&pool)
        .await
        .unwrap();
        runs.push(run);
    }
    let (org, verifier) = (f.org, f.verifier);
    let subject = ExitRunSubject {
        case: f.case,
        employee: f.employee,
        last_day: date!(2026 - 11 - 01),
        pay_date: date!(2026 - 11 - 04),
        package_digest: None,
    };
    let statement = statement(f.evidence, 4900);
    let owner = pool.clone();
    with_org_conn::<_, _, PgPayrollError>(&f.runtime, org, move |tx| {
        Box::pin(async move {
            submit_in_tx(tx, org, verifier, subject, &statement).await?;
            for run in runs {
                let mut close = owner.begin().await?;
                sqlx::query("SET LOCAL lock_timeout = '300ms'")
                    .execute(close.as_mut())
                    .await?;
                let waited = lifecycle::close_attendance_in_tx(
                    &mut close,
                    run,
                    *verifier.as_uuid(),
                    datetime!(2026-11-20 01:00 UTC),
                )
                .await;
                let waited = format!("{waited:?}");
                assert!(waited.contains("lock timeout"), "{waited}");
            }
            Ok(())
        })
    })
    .await
    .unwrap();
}

/// November, which the last day is in.
const PERIOD: (Date, Date) = (date!(2026 - 11 - 01), date!(2026 - 11 - 30));
const HIRED: Date = date!(2026 - 01 - 01);
/// The start of someone else a run pays, who joined after its attendance period.
const JOINED: Date = date!(2026 - 11 - 20);

impl Fixture {
    async fn first_group(&self) -> Uuid {
        let groups = self.store.list_pay_groups(self.org, self.verifier).await;
        groups.unwrap().items[0].id
    }

    async fn second_group(&self) -> Uuid {
        let mut second = input(self.entity);
        second.name = "Second group".into();
        let second = self
            .store
            .create_pay_group(self.org, self.verifier, second)
            .await;
        second.unwrap().id
    }

    async fn assign(&self, employee: Uuid, from: Option<Uuid>, to: Uuid, on: Date) {
        let input = AssignMembership {
            pay_group_id: to,
            employee_id: employee,
            effective_from: on,
            expected_pay_group_id: from,
        };
        let assigned = self
            .store
            .assign_membership(self.org, self.verifier, input)
            .await;
        assigned.unwrap();
    }

    /// Employs someone else in `group`, so its November run still pays a person once the leaver
    /// is off it.
    async fn colleague(&self, pool: &PgPool, group: Uuid) {
        // rls-arming: ok owner employs them before the runtime commands.
        let other: Uuid = sqlx::query_scalar(
            "UPDATE employees SET hire_date = $2::date::text WHERE id = (SELECT employee_id FROM users WHERE id = $1) RETURNING id",
        )
        .bind(self.reviewer.as_uuid())
        .bind(JOINED)
        .fetch_one(pool)
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, valid_from, cause, actor_id, command_id) \
             VALUES ($1, $2, $3, $4, 'MIGRATION', $5, gen_random_uuid())",
        )
        .bind(self.org.as_uuid())
        .bind(other)
        .bind(self.entity)
        .bind(JOINED)
        .bind(self.verifier.as_uuid())
        .execute(pool)
        .await
        .unwrap();
        self.assign(other, None, group, JOINED).await;
    }

    /// The November run of `group` with its roster, paid on `pay_date`.
    async fn staged(&self, pool: &PgPool, group: Uuid, pay_date: Date) -> Uuid {
        let mut tx = pool.begin().await.unwrap();
        let run: Uuid = sqlx::query_scalar(
            "INSERT INTO payroll_draft_runs (org_id, kind, pay_group_id, attribution_month, pay_date, period_start, period_end, \
               variable_period_start, variable_period_end, source_label, status, created_by) \
             VALUES ($1, 'REGULAR', $2, $4, $3, $4, $5, $4, '2026-11-15', 'November ' || $2, 'STAGED', $6) RETURNING id",
        )
        .bind(self.org.as_uuid())
        .bind(group)
        .bind(pay_date)
        .bind(PERIOD.0)
        .bind(PERIOD.1)
        .bind(self.verifier.as_uuid())
        .fetch_one(tx.as_mut())
        .await
        .unwrap();
        let lines =
            materialise_roster_in_tx(&mut tx, *self.org.as_uuid(), run, PERIOD.0, PERIOD.1).await;
        assert!(lines.unwrap() > 0);
        tx.commit().await.unwrap();
        run
    }

    /// Freezes November, as a close requires, and returns a close of `run` that has done its work
    /// and is yet to commit.
    async fn closing(
        &self,
        pool: &PgPool,
        run: Uuid,
    ) -> sqlx::Transaction<'static, sqlx::Postgres> {
        sqlx::query(
            "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
             VALUES ($1, 'payroll', $2, $3, 'freeze')",
        )
        .bind(self.org.as_uuid())
        .bind(PERIOD.0)
        .bind(PERIOD.1)
        .execute(pool)
        .await
        .unwrap();
        let mut close = pool.begin().await.unwrap();
        let at = datetime!(2026-12-01 01:00 UTC);
        lifecycle::close_attendance_in_tx(&mut close, run, *self.verifier.as_uuid(), at)
            .await
            .unwrap();
        close
    }

    /// Whether the leaver is on `run`.
    async fn is_on(&self, pool: &PgPool, run: Uuid) -> bool {
        sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM payroll_draft_lines \
             WHERE run_id = $1 AND employee_id = $2 AND calculation_status <> 'VOID')",
        )
        .bind(run)
        .bind(self.employee)
        .fetch_one(pool)
        .await
        .unwrap()
    }
}

async fn group_of(pool: &PgPool, run: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT pay_group_id FROM payroll_draft_runs WHERE id = $1")
        .bind(run)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// Submits the final pay while a close that takes the leaver off `run` is yet to commit.
async fn refused_after_the_close(pool: &PgPool, f: &Fixture, run: Uuid) -> KernelError {
    assert!(f.is_on(pool, run).await);
    let close = f.closing(pool, run).await;
    let settled = overlap(pool, close, submit_final_pay(f, 4900), ready(())).await;
    assert!(
        settled.overlapped,
        "the settlement did not wait for the close"
    );
    match settled.first.expect_err("filed under the group they left") {
        PgPayrollError::Domain(refused) => refused,
        other => panic!("{other:?}"),
    }
}

/// The leaver is on the first group's staged run and has since moved to the second. The close
/// that takes them off that run commits while the settlement waits for it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settlement_is_refused_when_the_close_it_waited_for_changes_its_group(pool: PgPool) {
    let f = leaver(&pool, "exit-moved", None).await;
    let (first, second) = (f.first_group().await, f.second_group().await);
    f.colleague(&pool, first).await;
    f.assign(f.employee, None, first, HIRED).await;
    let run = f.staged(&pool, first, PERIOD.1).await;
    f.assign(f.employee, Some(first), second, HIRED).await;

    let refused = refused_after_the_close(&pool, &f, run).await;
    assert_eq!(refused.code, Some("settlement_pay_group_changed"));

    let (again, created) = submit_final_pay(&f, 4900).await.unwrap();
    assert!(created);
    assert_eq!(group_of(&pool, again).await, second);
}

/// The leaver is on their group's staged run, and the assignment that put them there has since been
/// withdrawn: once the close takes them off, submitting again cannot help.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settlement_left_without_a_group_by_the_close_asks_for_one(pool: PgPool) {
    let f = leaver(&pool, "exit-groupless", None).await;
    let group = f.first_group().await;
    f.colleague(&pool, group).await;
    let run = f.staged(&pool, group, PERIOD.1).await;
    // rls-arming: ok owner withdraws the assignment before the runtime submit.
    sqlx::query("UPDATE employment_assignments SET superseded_at = now() WHERE employee_id = $1")
        .bind(f.employee)
        .execute(&pool)
        .await
        .unwrap();

    let refused = refused_after_the_close(&pool, &f, run).await;
    assert_eq!((refused.kind, refused.code), (ErrorKind::Conflict, None));
    assert!(refused.message.contains("unambiguous"), "{refused:?}");
}

/// The final pay is filed, so the close takes the leaver off their group's run while the
/// severance waits for it. Their group is the same, and so is its payday.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn severance_is_filed_when_the_close_it_waited_for_drops_a_settled_leaver(pool: PgPool) {
    let f = leaver(&pool, "exit-dropped", None).await;
    let group = f.first_group().await;
    f.colleague(&pool, group).await;
    let run = f.staged(&pool, group, PERIOD.1).await;
    submit_final_pay(&f, 4900).await.unwrap();
    assert!(f.is_on(&pool, run).await);

    let close = f.closing(&pool, run).await;
    let settled = overlap(&pool, close, submit_severance(&f), ready(())).await;
    assert!(settled.overlapped);
    assert!(!f.is_on(&pool, run).await, "the close dropped the leaver");
    let (severance, created) = settled.first.unwrap();
    assert!(created);
    assert_eq!(group_of(&pool, severance).await, group);
}

/// Submits a final pay due 4 November that waits for a close of another group's run, while the
/// leaver's own group stages the run that pays them on `pay_date`.
async fn staged_during_the_wait(
    pool: &PgPool,
    slug: &str,
    pay_date: Date,
) -> Result<Uuid, PgPayrollError> {
    let f = leaver(pool, slug, None).await;
    let (own, other) = (f.first_group().await, f.second_group().await);
    f.colleague(pool, other).await;
    f.assign(f.employee, None, own, HIRED).await;
    let run = f.staged(pool, other, PERIOD.1).await;
    let close = f.closing(pool, run).await;
    let staged = f.staged(pool, own, pay_date);
    let settled = overlap(pool, close, submit_final_pay(&f, 4900), staged).await;
    assert!(settled.overlapped && settled.meanwhile);
    assert!(f.is_on(pool, settled.second).await);
    let (filed, _) = settled.first?;
    assert_eq!(group_of(pool, filed).await, own);
    Ok(filed)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_settlement_is_filed_when_its_group_stages_a_run_during_the_wait(pool: PgPool) {
    staged_during_the_wait(&pool, "exit-staged", PERIOD.1)
        .await
        .unwrap();
}

/// The date is judged by the run staged during the wait, not by the payday read before it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_staged_during_the_wait_makes_a_later_payment_date_late(pool: PgPool) {
    let late = staged_during_the_wait(&pool, "exit-late", date!(2026 - 11 - 03)).await;
    let late = late.expect_err("paid after the regular payday");
    assert_eq!(late.kind(), ErrorKind::Validation, "{late:?}");
}

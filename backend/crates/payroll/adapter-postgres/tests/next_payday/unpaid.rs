// SPDX-License-Identifier: LicenseRef-Proprietary
//! A run keeps its people until its amounts are approved.
use super::*;

impl World {
    /// Another company, whose only group is paid on `day`, `month_offset` months after the month it pays for.
    pub(super) async fn company_paid(&self, pool: &PgPool, day: PayDay, month_offset: u8) -> Self {
        let entity = company(pool, self.org).await;
        let mut rules = group(entity, "Own");
        rules.pay_date_rule.day = day;
        rules.pay_date_rule.month_offset = month_offset;
        rules.attendance_cutoff_rule = None;
        let group = self.store.create_pay_group(self.org, self.admin, rules);
        World {
            entity,
            group: group.await.unwrap().id,
            runtime: self.runtime.clone(),
            store: self.store.clone(),
            ..*self
        }
    }

    /// Works here from the start of `day`, or with none, since before set-up existed; go-live is written once, so a
    /// test that moves it goes around the trigger.
    pub(super) async fn live_since(&self, pool: &PgPool, day: Option<Date>) {
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SET LOCAL session_replication_role = replica")
            .execute(tx.as_mut())
            .await
            .unwrap();
        // rls-arming: ok owner opens the company; the reads under test use console_rt.
        sqlx::query(
            "UPDATE tenant_phase SET phase = 'OPERATING', go_live_at = $2::date::timestamp AT TIME ZONE 'Asia/Seoul', \
             go_live_by = $3, go_live_preview_digest = $4 WHERE org_id = $1",
        )
        .bind(self.org.as_uuid())
        .bind(day)
        .bind(day.map(|_| self.admin.as_uuid()))
        .bind(day.map(|_| "a".repeat(64)))
        .execute(tx.as_mut())
        .await
        .unwrap();
        tx.commit().await.unwrap();
    }

    /// Every payroll `employee` waits for: its month, its day, and whether it needs no wage.
    async fn waits(&self, employee: Uuid) -> Vec<(Date, Date, bool)> {
        let next = self.next(self.admin).await.into_iter();
        next.filter(|next| next.employee_id == employee)
            .map(|next| (next.month, next.pay_on, next.has_wage))
            .collect()
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_run_already_made_keeps_its_own_dates_and_a_paid_one_is_behind_us(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let run = w
        .run(&pool, date!(2026 - 10 - 01), date!(2026 - 11 - 20))
        .await;
    let october = Some((
        date!(2026 - 10 - 01),
        Some(date!(2026 - 11 - 12)),
        date!(2026 - 11 - 20),
    ));
    assert_eq!(w.of(working).await, october);
    for paid in ["PAID", "ISSUED"] {
        w.set_status(&pool, run, paid).await;
        assert_eq!(w.month_of(working).await, Some(date!(2026 - 11 - 01)));
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payday_that_passed_is_still_the_persons_own_until_its_run_is_approved(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let joined_after = w.hire(&pool, 1, date!(2026 - 11 - 02), None).await[0];
    let yesterday = date!(2026 - 11 - 09);
    let run = w.run(&pool, date!(2026 - 10 - 01), yesterday).await;
    for open in ["READY_FOR_REVIEW", "CALCULATED", "SUBMITTED", "REJECTED"] {
        w.set_status(&pool, run, open).await;
        let (month, _, pay_on) = w.of(working).await.unwrap();
        assert_eq!(
            (month, pay_on),
            (date!(2026 - 10 - 01), yesterday),
            "{open}"
        );
    }
    // Its amounts are fixed and its day has passed, whether or not anyone marks it paid.
    for approved in ["APPROVED", "DISBURSEMENT_SCHEDULED"] {
        w.set_status(&pool, run, approved).await;
        assert_eq!(
            w.month_of(working).await,
            Some(date!(2026 - 11 - 01)),
            "{approved}"
        );
    }
    assert_eq!(w.month_of(joined_after).await, Some(date!(2026 - 11 - 01)));

    // A voided run pays nobody: the month is the group's own payday again, until another run takes its place.
    w.set_status(&pool, run, "VOID").await;
    let (month, _, pay_on) = w.of(working).await.unwrap();
    assert_eq!(
        (month, pay_on),
        (date!(2026 - 10 - 01), date!(2026 - 11 - 25))
    );
    let replacement = w
        .run(&pool, date!(2026 - 10 - 01), date!(2026 - 11 - 06))
        .await;
    assert_eq!(w.of(working).await.unwrap().2, date!(2026 - 11 - 06));
    w.set_status(&pool, replacement, "PAID").await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 11 - 01)));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_old_run_nobody_finished_is_behind_us_once_a_later_one_is_approved(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let april = w
        .run(&pool, date!(2026 - 04 - 01), date!(2026 - 05 - 25))
        .await;
    let september = w
        .run(&pool, date!(2026 - 09 - 01), date!(2026 - 10 - 23))
        .await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 04 - 01)));
    w.set_status(&pool, april, "REJECTED").await;
    for done in ["APPROVED", "DISBURSEMENT_SCHEDULED", "PAID"] {
        w.set_status(&pool, september, done).await;
        assert_eq!(
            w.month_of(working).await,
            Some(date!(2026 - 10 - 01)),
            "{done}"
        );
    }
    w.set_status(&pool, april, "PAID").await;
    w.set_status(&pool, september, "SUBMITTED").await;
    assert_eq!(w.month_of(working).await, Some(date!(2026 - 09 - 01)));
}

/// Payrolls are paid elsewhere, so their runs stay approved here.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approved_run_asks_no_wage_and_an_account_only_until_its_payday(pool: PgPool) {
    let w = world(&pool).await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let april = w
        .run(&pool, date!(2026 - 04 - 01), date!(2026 - 05 - 25))
        .await;
    assert_eq!(
        w.waits(working).await,
        [(date!(2026 - 04 - 01), date!(2026 - 05 - 25), false)]
    );
    w.set_status(&pool, april, "APPROVED").await;
    let october = (date!(2026 - 10 - 01), date!(2026 - 11 - 25));
    assert_eq!(
        w.waits(working).await,
        [(october.0, october.1, false)],
        "April's amounts no longer change"
    );

    let run = w.run(&pool, october.0, october.1).await;
    w.set_status(&pool, run, "APPROVED").await;
    let november = (date!(2026 - 11 - 01), date!(2026 - 12 - 24), false);
    assert_eq!(
        w.waits(working).await,
        [(october.0, october.1, true), november],
        "the transfer file still reads the salary account"
    );
    w.set_status(&pool, run, "PAID").await;
    assert_eq!(w.waits(working).await, [november]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payday_before_go_live_was_paid_elsewhere_unless_its_run_is_here(pool: PgPool) {
    let w = world(&pool)
        .await
        .company_paid(&pool, PayDay::Day(5), 1)
        .await;
    let working = w.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
    let october = (date!(2026 - 10 - 01), date!(2026 - 11 - 05), false);
    let november = (date!(2026 - 11 - 01), date!(2026 - 12 - 04), false);
    assert_eq!(w.waits(working).await, [november], "in set-up");
    for (live_since, first) in [
        (Some(date!(2026 - 11 - 09)), november),
        (Some(date!(2026 - 11 - 06)), november),
        (Some(date!(2026 - 11 - 05)), october),
        (Some(date!(2026 - 06 - 01)), october),
        (None, october),
    ] {
        w.live_since(&pool, live_since).await;
        assert_eq!(w.waits(working).await, [first], "live since {live_since:?}");
    }
    w.live_since(&pool, Some(date!(2026 - 11 - 09))).await;
    w.run(&pool, october.0, october.1).await;
    assert_eq!(w.waits(working).await, [october], "a run made here");
}

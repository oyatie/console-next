// SPDX-License-Identifier: LicenseRef-Proprietary
//! A month that has everything at once: somebody clocks in while it is closed, overtime is itemized
//! for somebody who then moves to another company, and the first company has two pay groups. The
//! three runs go on at the same time.
use super::*;
use console_platform_db::{
    assert_employee_payroll_period_open, period_lock::lock_attendance_month,
};
use console_platform_test_support::overlap::overlap;

/// Clocks `who` in on `day`, with the check and the locks of the clock-in route: what refused it.
async fn clock_in(shop: &Shop, who: Uuid, day: Date) -> Option<&'static str> {
    let mut tx = shop.org_tx().await;
    sqlx::query(
        "INSERT INTO employee_attendance_records (org_id, employee_id, actor_user_id, kind, occurred_at, work_date, \
           state_after, idempotency_key) \
         VALUES ($1, $2, $3, 'CLOCK_IN', $4::date + interval '9 hours', $4, 'CLOCKED_IN', gen_random_uuid()::text)",
    )
    .bind(shop.w.org)
    .bind(who)
    .bind(shop.w.admin)
    .bind(day)
    .execute(tx.as_mut())
    .await
    .unwrap();
    let open = assert_employee_payroll_period_open(&mut tx, shop.w.org, who, day).await;
    if open.is_ok() {
        tx.commit().await.unwrap();
    }
    open.err().map(|refused| refused.code.unwrap())
}

/// A pay group like the shop's, for `company`.
pub(super) async fn group_like(shop: &Shop, company: Uuid) -> Uuid {
    // rls-arming: ok owner seeds the group; requests use console_rt.
    sqlx::query_scalar(
        "INSERT INTO pay_groups (org_id, id, legal_entity_id, name, pay_date_rule, base_period, variable_period, \
           proration, channel, sensitive, pay_basis_allowed) \
         SELECT org_id, gen_random_uuid(), $2, 'Second', pay_date_rule, base_period, variable_period, proration, \
           channel, sensitive, pay_basis_allowed FROM pay_groups WHERE id = $1 RETURNING id",
    )
    .bind(shop.group)
    .bind(company)
    .fetch_one(&shop.pool)
    .await
    .unwrap()
}

/// Whom `run` pays, and what.
async fn pays(shop: &Shop, run: Uuid) -> Vec<(Uuid, i64)> {
    sqlx::query_as(
        "SELECT DISTINCT ON (l.id) l.employee_id, c.gross_won FROM payroll_draft_lines l \
         JOIN payroll_line_calculations c ON c.line_id = l.id \
         WHERE l.run_id = $1 AND l.calculation_status <> 'VOID' ORDER BY l.id, c.version DESC",
    )
    .bind(run)
    .fetch_all(&shop.pool)
    .await
    .unwrap()
}

/// Everybody is paid once, and the hour once, by the run its person is on in the end.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_month_with_everything_at_once_pays_everybody_and_every_hour_once(pool: PgPool) {
    let mut second = Uuid::nil();
    let mut left = Left::closed_by(pool, async |shop, month| {
        second = group_like(shop, shop.w.entity).await;
        let [leaves, stays, other] = shop.w.people;
        for (who, group) in [(leaves, shop.group), (stays, shop.group), (other, second)] {
            // rls-arming: ok owner seeds the memberships; requests use console_rt.
            sqlx::query("INSERT INTO employee_pay_group_assignments (org_id, employee_id, pay_group_id, effective_from) VALUES ($1, $2, $3, $4)")
                .bind(shop.w.org).bind(who).bind(group).bind(month_from_now(-3))
                .execute(&shop.pool).await.unwrap();
        }
        let days = shop.work_days(month, last_of(month)).await;
        let day = days[days.len() - 1];
        let mut judging = shop.pool.begin().await.unwrap();
        sqlx::query("LOCK TABLE attendance_entries IN ACCESS EXCLUSIVE MODE")
            .execute(judging.as_mut())
            .await
            .unwrap();
        let (close, beside) = (shop.close_month(month), clock_in(shop, stays, day));
        let at_once = overlap(&shop.pool, judging, close, beside).await;
        assert!(at_once.overlapped, "the close was judging");
        assert!(at_once.meanwhile, "the clock-in waited for the close");
        assert_eq!(at_once.second, None);
        assert_eq!(clock_in(shop, stays, day).await, Some("period_locked"));
    })
    .await;
    let (first, month) = (left.run, left.month);
    let [leaves, stays, other] = left.shop.w.people;
    left.moved(left.entity, left.workplace).await;
    assert_eq!(pays(&left.shop, first).await, [(stays, BASE)]);
    assert_eq!(left.receipts().await, 0);

    // One run is approved while the two others of the month are calculated.
    let second = left.run_of(second).await;
    let elsewhere = left.elsewhere().await;
    let mut busy = left.shop.pool.begin().await.unwrap();
    lock_attendance_month(&mut busy, left.shop.w.org, month)
        .await
        .unwrap();
    let calculated =
        async { tokio::join!(left.upload(second, 0, 0), left.upload(elsewhere, 0, HOUR)) };
    let at_once = overlap(&left.shop.pool, busy, left.approve(first), calculated).await;
    assert!(at_once.overlapped && !at_once.meanwhile);
    for (status, said) in [at_once.first, at_once.second.0, at_once.second.1] {
        assert_eq!(status, StatusCode::OK, "{said}");
    }
    let shop = &left.shop;
    assert_eq!(pays(shop, second).await, [(other, BASE)]);

    let (status, read) = shop
        .call(&shop.token, "GET", elsewhere, "exceptions", None)
        .await;
    assert_eq!(status, StatusCode::OK, "{read}");
    assert_eq!(read["items"][0]["overtime_pay_won"], HOUR, "{read}");
    left.answer_it(elsewhere, "CONFIRM").await;

    left.disbursed(first).await;
    left.paid(second).await;
    left.paid(elsewhere).await;
    assert_eq!(pays(shop, first).await, [(stays, BASE)]);
    assert_eq!(pays(shop, second).await, [(other, BASE)]);
    assert_eq!(pays(shop, elsewhere).await, [(leaves, BASE + HOUR)]);
    left.run = elsewhere;
    assert_eq!(left.receipts().await, 1);
}

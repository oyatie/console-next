// SPDX-License-Identifier: LicenseRef-Proprietary
//! People wait for the month payroll offers to make, on the day it would be paid.
use super::*;
use console_payroll_adapter_postgres::pay_groups::run_preview::{RunKind, RunRequest};

fn regular(group: Uuid) -> RunRequest {
    RunRequest {
        expected_attribution_month: None,
        pay_group_id: group,
        kind: RunKind::Regular,
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_month_waited_for_is_the_one_payroll_offers(pool: PgPool) {
    let w = world(&pool).await;
    // rls-arming: ok owner opens the company for payroll and reads its day.
    sqlx::query("UPDATE tenant_phase SET phase='OPERATING' WHERE org_id=$1")
        .bind(w.org.as_uuid())
        .execute(&pool)
        .await
        .unwrap();
    let today: Date = sqlx::query_scalar("SELECT entity_today()")
        .fetch_one(&pool)
        .await
        .unwrap();
    // On the first of a month the payday has passed on every other day of it; on the last it is still to come.
    for (day, month_offset) in [
        (PayDay::Day(1), 0),
        (PayDay::LastDay, 0),
        (PayDay::Day(1), 1),
        (PayDay::LastDay, 1),
    ] {
        let entity = company(&pool, w.org).await;
        let mut rules = group(entity, "Own");
        rules.pay_date_rule.day = day;
        rules.pay_date_rule.month_offset = month_offset;
        rules.attendance_cutoff_rule = None;
        let own = World {
            entity,
            group: w
                .store
                .create_pay_group(w.org, w.admin, rules)
                .await
                .unwrap()
                .id,
            runtime: w.runtime.clone(),
            store: w.store.clone(),
            ..w
        };
        let person = own.hire(&pool, 1, date!(2026 - 01 - 01), None).await[0];
        let agrees = async |when: &str| {
            let offer = own
                .store
                .preview_run(own.org, own.admin, regular(own.group))
                .await
                .unwrap();
            let next = own.next_on(own.admin, today).await;
            let waited = next.iter().find(|n| n.employee_id == person).unwrap();
            assert_eq!(
                (&waited.month.to_string()[..7], waited.pay_on),
                (offer.attribution_month.as_str(), offer.pay_date),
                "{day:?} of month +{month_offset}, {when}"
            );
            waited.month
        };
        let month = agrees("no run").await;
        let run = own
            .store
            .create_run(own.org, own.admin, regular(own.group))
            .await
            .unwrap();
        assert_eq!(run.attribution_month.unwrap(), month.to_string()[..7]);
        own.set_status(&pool, run.id, "VOID").await;
        assert_eq!(agrees("a voided run").await, month);
    }
}

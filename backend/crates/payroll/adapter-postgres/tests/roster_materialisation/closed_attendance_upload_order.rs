// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two uploads of overtime for the same people at once, their rows in opposite orders.
use super::{closed_days, closed_month};
use crate::pay_group::{JUNE, member, single_group_run};
use crate::places::{close, user};
use console_payroll_adapter_postgres::lifecycle::LifecycleError;
use console_payroll_adapter_postgres::lifecycle::wage_sources::{
    WageSourceRow, record_wage_sources_in_tx,
};
use console_platform_test_support::overlap::overlap;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// One hour of overtime on `day` for each of these people, in their order.
async fn upload(
    pool: &PgPool,
    (run, actor): (Uuid, Uuid),
    day: &str,
    people: Vec<Uuid>,
) -> Result<(), LifecycleError> {
    let row = |person: Uuid| -> WageSourceRow {
        serde_json::from_value(json!({
            "employee_id": person, "expected_revision": 0, "source_ref": "VERIFIED-JUNE",
            "payroll": {"monthly_gross_pay_won": 3_000_000, "base_pay_won": 2_991_000, "overtime_pay_won": 9_000,
                "nts_tax_row": {"table_version": "verified", "monthly_income_tax_won": 74_350, "local_income_tax_won": 7_430}},
            "reconciliation": {"imported_gross_won": 2_991_000, "items": [{
                "work": {"employee_id": person, "work_date": day, "from_minutes": 1080, "to_minutes": 1140,
                    "entry_id": Uuid::new_v4(), "evidence_kind": "DECISION", "evidence_id": Uuid::new_v4()},
                "pay_component": "OVERTIME", "imported_won": 0, "entitlement_won": 9_000}]},
        }))
        .unwrap()
    };
    let rows: Vec<_> = people.into_iter().map(row).collect();
    let mut tx = pool.begin().await?;
    record_wage_sources_in_tx(&mut tx, run, actor, &rows).await?;
    tx.commit().await?;
    Ok(())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_uploads_in_opposite_orders_are_both_stored(pool: PgPool) {
    let (f, entity, site) = single_group_run(&pool, "REGULAR").await;
    let june = closed_month(&pool, f.org, JUNE.0, JUNE.1).await;
    let mut people = Vec::new();
    for name in ["one", "two", "three"] {
        let person = member(&pool, &f, name, (entity, site)).await;
        closed_days(&pool, f.org, june, person, JUNE).await;
        people.push(person);
    }
    people.sort();
    assert_eq!(close(&pool, &f).await, Ok(()));
    let other: Uuid = sqlx::query_scalar(
        "INSERT INTO payroll_draft_runs (org_id, period_start, period_end, source_label, status) \
         SELECT org_id, period_start, period_end, 'other', 'ATTENDANCE_CLOSED' FROM payroll_draft_runs WHERE id = $1 \
         RETURNING id",
    )
    .bind(f.run)
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO payroll_draft_lines (org_id, run_id, employee_id, employee_source_key, employee_display_name, \
           employee_company) \
         SELECT org_id, $2, employee_id, employee_source_key, employee_display_name, employee_company \
         FROM payroll_draft_lines WHERE run_id = $1",
    )
    .bind(f.run)
    .bind(other)
    .execute(&pool)
    .await
    .unwrap();
    let actor = user(&pool, f.org).await;
    // Whoever holds the one in the middle lets each upload take the people before that one.
    let mut middle = pool.begin().await.unwrap();
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('payroll-overtime:' || $1::text, 0))",
    )
    .bind(people[1])
    .execute(middle.as_mut())
    .await
    .unwrap();
    let back = people.iter().rev().copied().collect();
    let beside = overlap(
        &pool,
        middle,
        upload(&pool, (f.run, actor), "2026-06-02", people),
        upload(&pool, (other, actor), "2026-06-03", back),
    )
    .await;
    assert!(beside.overlapped && !beside.meanwhile);
    beside.first.unwrap();
    beside.second.unwrap();
}

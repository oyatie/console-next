// SPDX-License-Identifier: LicenseRef-Proprietary
//! Readers the hire-date follow checks after a correction: the worker register, notice pay, and
//! the record after an exit.

use console_hr_adapter_postgres::clock::today_kst;
use console_hr_adapter_postgres::statutory::RegisterQuery;
use serde_json::json;
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

use super::fixture::Fixture;

/// The person's cells on the worker register of `site` as of `on`.
pub(super) async fn register_cells(
    f: &Fixture,
    site: Uuid,
    employee: Uuid,
    on: time::Date,
) -> Vec<String> {
    let query = RegisterQuery {
        workplace_id: site,
        as_of: on.to_string(),
        after: None,
        limit: None,
    };
    let page =
        f.hr.worker_register(f.principal.clone(), query)
            .await
            .unwrap();
    let row = page.items.into_iter().find(|r| r.employee_id == employee);
    row.expect("on the register").cells
}

/// An exit ten days out on the record; the backfilled employment period keeps no exit.
pub(super) async fn exit_on_record(pool: &PgPool, employee: Uuid) {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "UPDATE employees SET exit_on = entity_today() + 10, \
         exit_date = (entity_today() + 10)::text WHERE id = $1",
    )
    .bind(employee)
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// Notice for a dismissal ten days out, served today: owed only past the minimum service.
pub(super) async fn notice_owed(f: &Fixture, employee: Uuid) -> Option<bool> {
    let query = serde_json::from_value(json!({
        "effective_exit_date": (today_kst() + Duration::days(10)).to_string(),
        "exit_reason_code": "DISCIPLINARY_DISMISSAL",
        "dismissal_notice_served_on": today_kst().to_string(),
    }))
    .unwrap();
    let guards =
        f.hr.employee_exit_guards(f.principal.clone(), employee, query)
            .await
            .unwrap();
    guards.notice_pay.and_then(|pay| pay.owed)
}

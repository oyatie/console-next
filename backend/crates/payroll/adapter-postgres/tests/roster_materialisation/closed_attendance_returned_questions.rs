// SPDX-License-Identifier: LicenseRef-Proprietary
//! What can be answered about the overtime of someone while they are off the run, and what is
//! left of the answer once they are back on it.
use super::*;
use console_payroll_adapter_postgres::approval_steps::load_payroll_decision_version_in_tx;
use console_payroll_adapter_postgres::lifecycle::resolve_exceptions_in_tx;

/// An open overtime question about the dropped person, carried here from `from`.
async fn question(
    pool: &PgPool,
    d: &Dropped,
    from: Option<Uuid>,
    detail: serde_json::Value,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO payroll_run_exceptions (org_id, run_id, employee_id, employee_display_name, kind, severity, \
           summary_ko, detail, carried_from_run_id) \
         VALUES ($1, $2, $3, 'dropped', 'OVERTIME_ALLOWANCE', 'warn', 'asked', $4, $5) RETURNING id",
    )
    .bind(d.f.org)
    .bind(d.f.run)
    .bind(d.dropped)
    .bind(detail)
    .bind(from)
    .fetch_one(pool)
    .await
    .unwrap()
}

async fn answer(pool: &PgPool, d: &Dropped, id: Uuid, action: &str) -> Result<(), String> {
    let actor = user(pool, d.f.org).await;
    let mut tx = pool.begin().await.unwrap();
    let version = load_payroll_decision_version_in_tx(&mut tx, d.f.org, d.f.run)
        .await
        .unwrap()
        .unwrap();
    resolve_exceptions_in_tx(
        &mut tx,
        d.f.run,
        [id],
        actor,
        action,
        Some("Agreed"),
        &version,
    )
    .await
    .map_err(|error| error.to_string())?;
    tx.commit().await.unwrap();
    Ok(())
}

async fn status(pool: &PgPool, id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM payroll_run_exceptions WHERE id = $1")
        .bind(id)
        .fetch_one(pool)
        .await
        .unwrap()
}

/// The run's own question asks for the items of pay that comes back with the line.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn items_stay_owed_while_the_line_is_off_the_run(pool: PgPool) {
    let d = left(&pool).await;
    let owed = serde_json::json!({ "overtime_hours": null, "requires_itemization": true });
    let id = question(&pool, &d, None, owed).await;
    for action in ["CONFIRM", "HOLD"] {
        let refused = answer(&pool, &d, id, action).await.unwrap_err();
        assert!(
            refused.contains("itemize the imported overtime"),
            "{refused}"
        );
    }
    assert_eq!(status(&pool, id).await, "OPEN");
}

/// Disputed time held while its person was off the run is asked about again with their pay.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_answer_given_while_off_the_run_ends_with_the_return(pool: PgPool) {
    let d = left(&pool).await;
    let (entity, _) = run_group(&pool, d.f.run).await;
    let may = (date!(2026 - 05 - 01), date!(2026 - 05 - 31));
    let from = other_run(&pool, &d, entity, ("REGULAR", "PAID", may)).await;
    let disputed = serde_json::json!({ "attendance_holds": [{ "employee_id": d.dropped, "work_date": "2026-05-12",
        "from_minutes": 1080, "to_minutes": 1140, "entry_id": Uuid::new_v4() }] });
    let id = question(&pool, &d, Some(from), disputed).await;
    assert_eq!(answer(&pool, &d, id, "HOLD").await, Ok(()));
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    assert_eq!(status(&pool, id).await, "HELD");
    exit(&pool, d.dropped, None, "ACTIVE").await;
    assert_eq!(calculate(&pool, d.f.run).await, Ok(()));
    assert_ne!(line(&pool, d.f.run, d.dropped).await.0, "VOID");
    assert_eq!(status(&pool, id).await, "OPEN");
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! A contract recorded while settlement figures are computed or filed waits for them, or they for it: the
//! figures never mix the contract they were computed from with another.
use super::ordinary_day::draft;
use super::*;

/// Whether some session of this test's database is waiting on a lock, polled for up to five seconds.
pub(super) async fn a_session_waits_on_a_lock(pool: &PgPool) -> bool {
    for _ in 0..250 {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity \
             WHERE wait_event_type = 'Lock' AND datname = current_database()) \
             FROM pg_sleep(0.02)",
        )
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting {
            return true;
        }
    }
    false
}

/// What the contract writer does: hold the person, then write their row (a four-day schedule, eight
/// hours a day), left uncommitted.
async fn recording(pool: &PgPool, w: &World) -> sqlx::Transaction<'static, sqlx::Postgres> {
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM employees WHERE org_id = $1 AND id = $2 FOR UPDATE")
        .bind(w.org)
        .bind(w.in_a)
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("INSERT INTO employee_contracts(org_id,employee_id,created_by,command_id,kind,start_date,wage_won,pay_unit,weekly_minutes,daily_minutes,scheduled_days_per_week,weekly_paid_minutes) VALUES($1,$2,$3,gen_random_uuid(),'OPEN_ENDED','2024-10-13',3000000,'MONTHLY',1920,480,4,480)")
        .bind(w.org).bind(w.in_a).bind(w.hr_one).execute(tx.as_mut()).await.unwrap();
    tx
}

/// The writer commits only once the other side is seen waiting for it.
async fn commit_once_waited(pool: &PgPool, tx: sqlx::Transaction<'static, sqlx::Postgres>) -> bool {
    let waited = a_session_waits_on_a_lock(pool).await;
    tx.commit().await.unwrap();
    waited
}

/// Submit waits for a contract being recorded, then sees it and refuses the figures computed before it.
/// The writer refuses a former employee's record; the row stands in for one recorded by a governed path.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_submit_waits_for_a_contract_being_recorded_and_refuses_the_figures_it_changes(
    pool: PgPool,
) {
    let (w, c) = prepared(&pool, "2024-10-13", "2026-10-13").await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    w.hr.apply_due((time::OffsetDateTime::now_utc() + Duration::hours(9)).date())
        .await
        .unwrap();
    assert_eq!(
        draft(&w, id).await.unwrap()["daily_wage_basis"],
        "STANDARD_WEEK_ASSUMED"
    );
    let writer = recording(&pool, &w).await;
    let submit = w.hr.draft_exit_approval(
        w.hr(w.hr_one),
        id,
        serde_json::from_value(json!({"submit":true})).unwrap(),
    );
    let (submitted, waited) = tokio::join!(submit, commit_once_waited(&pool, writer));
    assert_eq!(
        (waited, submitted.map(|c| c.status).map_err(|e| e.code)),
        (true, Err("settlement_inputs_changed"))
    );
}

/// Figures computed while the exit is scheduled wait for a contract being recorded, and are computed from it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn figures_wait_for_a_contract_being_recorded_and_are_computed_from_it(pool: PgPool) {
    let exit = (time::OffsetDateTime::now_utc() + Duration::days(30)).date();
    let (w, c) = prepared(&pool, "2024-10-13", &exit.to_string()).await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    let writer = recording(&pool, &w).await;
    let (computed, waited) = tokio::join!(draft(&w, id), commit_once_waited(&pool, writer));
    assert_eq!(
        (waited, computed.unwrap()["daily_wage_basis"].clone()),
        (true, json!("CONTRACT"))
    );
}

/// HQ confirmation with the wage figures waits for a contract being recorded, and computes from it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn hq_confirmation_with_wage_figures_waits_for_a_contract_being_recorded(pool: PgPool) {
    let w = live(&pool).await;
    sqlx::query("UPDATE employees SET hire_on=$2::text::date, hire_date=$2 WHERE id=$1")
        .bind(w.in_a)
        .bind("2024-10-13")
        .execute(&pool)
        .await
        .unwrap();
    let c = report(&w, w.in_a, Some("PERSONAL"), "2026-10-13")
        .await
        .unwrap();
    let c = confirm(&w, &c, json!({})).await.unwrap();
    let writer = recording(&pool, &w).await;
    let hq = confirm(
        &w,
        &c,
        json!({"hq_confirmation":true,"settlement_input":wage_input()}),
    );
    let (confirmed, waited) = tokio::join!(hq, commit_once_waited(&pool, writer));
    assert_eq!(
        (
            waited,
            confirmed.unwrap()["settlement_package"]["daily_wage_basis"].clone()
        ),
        (true, json!("CONTRACT"))
    );
}

/// Submit waits for a hire date being corrected, then refuses the figures computed before it: the service dates
/// are read under the person lock. A person whose employment record awaits confirmation takes them from the
/// person's own record, which a governed correction of the hire date rewrites after locking the person.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_submit_waits_for_a_hire_date_being_corrected_and_refuses_the_figures_it_changes(
    pool: PgPool,
) {
    let (w, c) = prepared(&pool, "2024-10-13", "2026-10-13").await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    w.hr.apply_due((time::OffsetDateTime::now_utc() + Duration::hours(9)).date())
        .await
        .unwrap();
    let mut setup = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(setup.as_mut())
        .await
        .unwrap();
    sqlx::query("UPDATE employment_heads SET needs_confirmation=true WHERE employee_id=$1")
        .bind(w.in_a)
        .execute(setup.as_mut())
        .await
        .unwrap();
    setup.commit().await.unwrap();
    draft(&w, id).await.unwrap();
    let mut writer = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role=replica")
        .execute(writer.as_mut())
        .await
        .unwrap();
    for statement in [
        "SELECT 1 FROM employees WHERE id = $1 FOR UPDATE",
        "UPDATE employees SET hire_on='2023-10-13', hire_date='2023-10-13' WHERE id = $1",
    ] {
        sqlx::query(statement)
            .bind(w.in_a)
            .execute(writer.as_mut())
            .await
            .unwrap();
    }
    let submit = w.hr.draft_exit_approval(
        w.hr(w.hr_one),
        id,
        serde_json::from_value(json!({"submit":true})).unwrap(),
    );
    let (submitted, waited) = tokio::join!(submit, commit_once_waited(&pool, writer));
    assert_eq!(
        (waited, submitted.map(|c| c.status).map_err(|e| e.code)),
        (true, Err("settlement_inputs_changed"))
    );
}

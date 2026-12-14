// SPDX-License-Identifier: LicenseRef-Proprietary
//! Everything that locks both a person and their exit case locks the person first, so a settlement draft and a
//! writer holding the person never wait on each other: one waits, then both finish.
use super::inputs_race::a_session_waits_on_a_lock;
use super::ordinary_day::draft;
use super::*;

/// A writer holds the person, then wants their exit case (`case_sql`, bound to the org and the person) while
/// a settlement draft runs. Returns whether the writer saw the draft waiting, what the writer's statement
/// came to, and the draft's case status.
async fn draft_against(
    pool: &PgPool,
    case_sql: &'static str,
) -> (bool, Result<(), String>, Result<String, String>) {
    let (w, c) = prepared(pool, "2024-10-13", "2026-10-13").await;
    let id: Uuid = c["id"].as_str().unwrap().parse().unwrap();
    w.hr.apply_due((time::OffsetDateTime::now_utc() + Duration::hours(9)).date())
        .await
        .unwrap();
    let mut writer = pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM employees WHERE org_id = $1 AND id = $2 FOR UPDATE")
        .bind(w.org)
        .bind(w.in_a)
        .execute(writer.as_mut())
        .await
        .unwrap();
    let wants_the_case = async {
        let waited = a_session_waits_on_a_lock(pool).await;
        let done = match sqlx::query(case_sql)
            .bind(w.org)
            .bind(w.in_a)
            .execute(writer.as_mut())
            .await
        {
            Ok(_) => writer.commit().await,
            Err(error) => Err(error),
        };
        (waited, done.map_err(|e| e.to_string()))
    };
    let (drafted, (waited, written)) = tokio::join!(draft(&w, id), wants_the_case);
    (
        waited,
        written,
        drafted
            .map(|p| p["status"].as_str().unwrap().to_owned())
            .map_err(|e| e.message),
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_draft_waits_for_a_writer_holding_the_person_who_then_locks_the_case(pool: PgPool) {
    let sql = "SELECT 1 FROM employee_exit_cases WHERE org_id = $1 AND employee_id = $2 FOR UPDATE";
    assert_eq!(
        draft_against(&pool, sql).await,
        (true, Ok(()), Ok("APPROVAL_DRAFTED".to_owned()))
    );
}

/// What rehire does with an open exit case: hold the person, then stamp the case's notice service start.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_draft_waits_for_a_rehire_of_the_same_person(pool: PgPool) {
    let sql = "UPDATE employee_exit_cases c SET notice_service_start=e.hire_on FROM employees e WHERE c.org_id=$1 AND c.employee_id=$2 AND e.org_id=c.org_id AND e.id=c.employee_id AND c.notice_service_start IS NULL AND e.hire_on <= c.effective_exit_date";
    assert_eq!(
        draft_against(&pool, sql).await,
        (true, Ok(()), Ok("APPROVAL_DRAFTED".to_owned()))
    );
}

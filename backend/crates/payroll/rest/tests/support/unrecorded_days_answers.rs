// SPDX-License-Identifier: LicenseRef-Proprietary
//! One answer to the questions about several people, pressed while a colleague is at them too.
use super::*;
use console_platform_test_support::overlap::overlap;

/// A calculated run that asks about three people, its questions in the order they are answered.
async fn asked(shop: &Shop) -> (Uuid, Vec<Uuid>) {
    shop.close_early().await;
    let (from, to) = (month_from_now(2), last_of(month_from_now(2)));
    let paid = contract(&shop.w, shop.w.people[1], "HOURLY", from)
        + &hourly_wage(&shop.w, shop.w.people[2], from);
    attendance::seed(&shop.pool, paid).await;
    shop.on(to + Duration::days(1)).await;
    let run = shop.run(from, to).await;
    shop.calculate(run, 0).await;
    let asked = shop.asked(run).await;
    let mut ids: Vec<Uuid> = asked.iter().map(|q| q.0.parse().unwrap()).collect();
    ids.sort();
    assert_eq!(ids.len(), 3);
    (run, ids)
}

/// What stands for each question, and how many answers the audit has.
async fn answers(shop: &Shop, run: Uuid) -> (Vec<Option<String>>, i64) {
    let reasons = sqlx::query_scalar(
        "SELECT resolved_reason FROM payroll_run_exceptions WHERE run_id = $1 ORDER BY id",
    );
    let audited = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'payroll_run.exception_resolve'",
    );
    (
        reasons.bind(run).fetch_all(&shop.pool).await.unwrap(),
        audited.fetch_one(&shop.pool).await.unwrap(),
    )
}

fn answer(version: &Value, reason: &str, ids: &[Uuid]) -> Option<Value> {
    Some(
        json!({"action": "CONFIRM", "reason": reason, "exception_ids": ids, "expected_version": version}),
    )
}

const PATH: &str = "exceptions/resolve";

/// A colleague answered one of the questions since: nobody gets the answer, neither those before
/// that question nor those after it, and the colleague's stands.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_answer_refused_for_one_person_answers_nobody(pool: PgPool) {
    let shop = shop(pool).await;
    let (run, ids) = asked(&shop).await;
    let version = shop.version(run).await;
    let theirs = answer(&version, "Theirs", &ids[1..2]);
    shop.done(run, PATH, theirs).await;
    let (status, refused) = shop
        .call(
            &shop.decider,
            "POST",
            run,
            PATH,
            answer(&version, "Mine", &ids),
        )
        .await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (StatusCode::CONFLICT, &json!("already_resolved"))
    );
    let stands = [None, Some("Theirs".into()), None].to_vec();
    assert_eq!(answers(&shop, run).await, (stands, 1));
}

/// Attendance still disputes the overtime of the last one: nobody gets the answer.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_answer_one_question_cannot_take_yet_answers_nobody(pool: PgPool) {
    let shop = shop(pool).await;
    let (run, ids) = asked(&shop).await;
    attendance::seed(&shop.pool, format!(
        "UPDATE payroll_run_exceptions SET kind = 'OVERTIME_ALLOWANCE', \
             detail = CASE id WHEN '{}' THEN '{{\"attendance_holds\": []}}' ELSE '{{}}' END::jsonb WHERE run_id = '{run}'",
        ids[2]
    )).await;
    let version = shop.version(run).await;
    let all = answer(&version, "Mine", &ids);
    let (status, refused) = shop.call(&shop.token, "POST", run, PATH, all).await;
    assert_eq!(
        (status, &refused["error"]["code"]),
        (StatusCode::CONFLICT, &json!("invalid_state"))
    );
    assert_eq!(answers(&shop, run).await, (vec![None; 3], 0));
}

/// Two people press at once. The first has the run until everyone is answered, so what it was
/// checked against once holds for all; the second waits, and is refused.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn of_two_answers_at_once_the_first_is_everyones(pool: PgPool) {
    let shop = shop(pool).await;
    let (run, ids) = asked(&shop).await;
    let version = shop.version(run).await;
    let mut middle = shop.pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM payroll_run_exceptions WHERE id = $1 FOR UPDATE")
        .bind(ids[1])
        .execute(middle.as_mut())
        .await
        .unwrap();
    let press = |token, reason| shop.call(token, "POST", run, PATH, answer(&version, reason, &ids));
    let second = async {
        let free = sqlx::query("SELECT 1 FROM payroll_draft_runs WHERE id = $1 FOR UPDATE NOWAIT")
            .bind(run)
            .execute(&shop.pool)
            .await;
        (free, press(&shop.decider, "Second").await)
    };
    let beside = overlap(&shop.pool, middle, press(&shop.token, "First"), second).await;
    assert!(
        beside.overlapped,
        "the first did not wait at the middle one"
    );
    let (free, (status, refused)) = beside.second;
    assert!(free.is_err(), "the run was free between two answers");
    assert_eq!(beside.first, (StatusCode::OK, json!({"resolved": 3})));
    assert_eq!(
        (status, &refused["error"]["code"]),
        (StatusCode::CONFLICT, &json!("already_resolved"))
    );
    let stands = vec![Some("First".to_owned()); 3];
    assert_eq!(answers(&shop, run).await, (stands, 3));
}

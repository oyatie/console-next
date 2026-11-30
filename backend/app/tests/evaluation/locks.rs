// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use tokio::task::JoinHandle;

/// Reviewers in one cycle write side by side: a save stopped mid-transaction
/// holds its own subject, not the cycle, so another reviewer's save and a late
/// enrollment pass it while another write on its subject queues. A stage change
/// still waits for the saves in flight, and a save behind an uncommitted stage
/// change waits for it and then sees the new stage. Reads wait for none.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn reviewers_in_one_cycle_write_side_by_side_and_stage_changes_exclude_them(pool: PgPool) {
    let f = Fixture::new(&pool).await;
    let router = f.router(&pool).await;
    let cycle = json!({"name": "Lock check", "kind": "REGULAR", "period_label": "2026-Q4", "due_date": "2026-12-31"});
    let (_, cycle) = send(&router, "POST", CYCLES, Some(&f.admin), Some(cycle)).await;
    let cycle_id = cycle["id"].as_str().unwrap().to_owned();
    let goals = json!({"goals": [{"title": "Lock check", "metric_kind": "KPI", "target_label": "Done", "weight_pct": 100}]});
    let mut subjects = Vec::new();
    // The admin's account is linked to the second employee, so it reviews itself there.
    for employee in [f.employee_a, f.employee_b] {
        let enrol =
            json!({"cycle_id": cycle_id, "employee_id": employee, "manager_user_id": f.manager_id});
        let (status, subject) = send(&router, "POST", SUBJECTS, Some(&f.admin), Some(enrol)).await;
        assert_eq!(status, StatusCode::CREATED, "{subject}");
        let id = subject["id"].as_str().unwrap().to_owned();
        let goals_path = format!("{SUBJECTS}/{id}/goals");
        let (status, body) = send(
            &router,
            "PUT",
            &goals_path,
            Some(&f.manager),
            Some(goals.clone()),
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{body}");
        subjects.push(id);
    }
    let open = format!("{CYCLES}/{cycle_id}/open");
    let (status, body) = send(&router, "POST", &open, Some(&f.admin), None).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (first, second) = (&subjects[0], &subjects[1]);
    let draft = json!({"grade": "B", "evidence_links": []});
    let manager_review = format!("{SUBJECTS}/{first}/reviews/manager");
    let (status, body) = send(
        &router,
        "PUT",
        &manager_review,
        Some(&f.manager),
        Some(draft.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");

    // Stop the manager's next save on its own review row, after it has taken the subject and cycle locks.
    let mut stop = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM evaluation_reviews WHERE subject_id = $1 FOR UPDATE")
        .bind(Uuid::parse_str(first).unwrap())
        .fetch_one(&mut *stop)
        .await
        .unwrap();
    let stop_pid = backend_pid(&mut stop).await;
    let stopped = spawn_send(
        &router,
        "PUT",
        manager_review,
        &f.manager,
        Some(draft.clone()),
    );
    let stopped_pid = waiter_on(&pool, stop_pid, &[]).await;

    // Another reviewer in the same cycle saves meanwhile, without queueing behind it.
    let self_review = format!("{SUBJECTS}/{second}/reviews/self");
    let other = spawn_send(&router, "PUT", self_review, &f.admin, Some(draft.clone()));
    let (status, body) = finishes_past(&pool, stopped_pid, other).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    // So does a late enrollment into the open cycle.
    let late_joiner = seed_employee(&pool, OrgId::one(), "Late Joiner", "Quality", 8).await;
    let enrol =
        json!({"cycle_id": cycle_id, "employee_id": late_joiner, "manager_user_id": f.manager_id});
    let enrolment = spawn_send(&router, "POST", SUBJECTS.to_owned(), &f.admin, Some(enrol));
    let (status, body) = finishes_past(&pool, stopped_pid, enrolment).await;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(
        waiter_on(&pool, stop_pid, &[]).await,
        stopped_pid,
        "the stopped save is still in flight"
    );
    // Another write on the stopped save's subject queues behind it.
    let goals_path = format!("{SUBJECTS}/{first}/goals");
    let same_subject = spawn_send(&router, "PUT", goals_path, &f.admin, Some(goals));
    let queued = waiter_on(&pool, stopped_pid, &[]).await;

    // A stage change waits for the saves in flight.
    let calibrate = format!("{CYCLES}/{cycle_id}/start-calibration");
    let stage_change = spawn_send(&router, "POST", calibrate, &f.admin, None);
    waiter_on(&pool, stopped_pid, &[queued]).await;
    stop.rollback().await.unwrap();
    let (status, body) = stopped.await.unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = same_subject.await.unwrap();
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = stage_change.await.unwrap();
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "manager reviews are still drafts: {body}"
    );

    // A save behind an uncommitted stage change waits, then sees the closed stage and writes nothing.
    let mut stage = pool.begin().await.unwrap();
    sqlx::query("UPDATE evaluation_cycles SET stage = 'CALIBRATION', calibration_started_at = now() WHERE id = $1")
        .bind(Uuid::parse_str(&cycle_id).unwrap())
        .execute(&mut *stage)
        .await
        .unwrap();
    let stage_pid = backend_pid(&mut stage).await;
    let read = spawn_send(
        &router,
        "GET",
        format!("{SUBJECTS}/{first}"),
        &f.manager,
        None,
    );
    let (status, body) = finishes_past(&pool, stage_pid, read).await;
    assert_eq!(
        status,
        StatusCode::OK,
        "a read waits for no stage change: {body}"
    );
    let late = format!("{SUBJECTS}/{first}/reviews/self");
    let late = spawn_send(&router, "PUT", late, &f.subject, Some(draft));
    waiter_on(&pool, stage_pid, &[]).await;
    stage.commit().await.unwrap();
    let (status, body) = late.await.unwrap();
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let written: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM evaluation_reviews WHERE subject_id = $1 AND kind = 'SELF'",
    )
    .bind(Uuid::parse_str(first).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(written, 0, "a save refused at the new stage writes nothing");
}

async fn backend_pid(tx: &mut sqlx::Transaction<'_, sqlx::Postgres>) -> i32 {
    sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut **tx)
        .await
        .unwrap()
}

fn spawn_send(
    router: &axum::Router,
    method: &'static str,
    uri: String,
    token: &str,
    body: Option<Value>,
) -> JoinHandle<(StatusCode, Value)> {
    let (router, token) = (router.clone(), token.to_owned());
    tokio::spawn(async move { send(&router, method, &uri, Some(&token), body).await })
}

/// A backend other than `known` that queues on a lock `holder` holds, once one does.
async fn waiter_on(pool: &PgPool, holder: i32, known: &[i32]) -> i32 {
    for _ in 0..2048 {
        let waiter: Option<i32> = sqlx::query_scalar(
            "SELECT min(pid) FROM pg_stat_activity \
             WHERE $1 = ANY(pg_blocking_pids(pid)) AND pid <> ALL($2)",
        )
        .bind(holder)
        .bind(known)
        .fetch_one(pool)
        .await
        .unwrap();
        if let Some(pid) = waiter {
            return pid;
        }
        tokio::task::yield_now().await;
    }
    panic!("no request queued on backend {holder}");
}

/// Finish `request`, failing as soon as anything queues on a lock `holder` holds.
async fn finishes_past(
    pool: &PgPool,
    holder: i32,
    request: JoinHandle<(StatusCode, Value)>,
) -> (StatusCode, Value) {
    for _ in 0..2048 {
        if request.is_finished() {
            return request.await.unwrap();
        }
        let queued: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity WHERE $1 = ANY(pg_blocking_pids(pid)))",
        )
        .bind(holder)
        .fetch_one(pool)
        .await
        .unwrap();
        assert!(!queued, "the request queued behind backend {holder}");
        tokio::task::yield_now().await;
    }
    panic!("the request did not finish");
}

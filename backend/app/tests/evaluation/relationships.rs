// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn review_identity_relationships_fail_closed_by_kind(pool: PgPool) {
    let f = Fixture::new(&pool).await;
    let router = f.router(&pool).await;

    let (_, cycle) = send(
        &router,
        "POST",
        CYCLES,
        Some(&f.admin),
        Some(json!({"name": "관계 검증", "kind": "REGULAR", "period_label": "2026-Q4", "due_date": "2026-12-31"})),
    )
    .await;
    let cycle_id = cycle["id"].as_str().unwrap();
    let (_, subject) = send(
        &router,
        "POST",
        SUBJECTS,
        Some(&f.admin),
        Some(json!({"cycle_id": cycle_id, "employee_id": f.employee_a, "manager_user_id": f.manager_id})),
    )
    .await;
    let subject_id = subject["id"].as_str().unwrap();
    let (_, _) = send(
        &router,
        "PUT",
        &format!("{SUBJECTS}/{subject_id}/goals"),
        Some(&f.manager),
        Some(json!({"goals": [{"title": "관계 검증", "metric_kind": "KPI", "target_label": "완료", "weight_pct": 100}]})),
    )
    .await;
    let (status, _) = send(
        &router,
        "POST",
        &format!("{CYCLES}/{cycle_id}/open"),
        Some(&f.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    let self_path = format!("{SUBJECTS}/{subject_id}/reviews/self");
    let manager_path = format!("{SUBJECTS}/{subject_id}/reviews/manager");
    let draft = json!({"grade": "A", "evidence_links": []});

    let (status, detail) = send(
        &router,
        "GET",
        &format!("{SUBJECTS}/{subject_id}"),
        Some(&f.subject),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "linked subject detail: {detail}");
    let (status, _) = send(
        &router,
        "GET",
        &format!("{SUBJECTS}/{subject_id}"),
        Some(&f.unlinked),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // The assigned manager is linked, but cannot impersonate the subject.
    let (status, _) = send(
        &router,
        "PUT",
        &self_path,
        Some(&f.manager),
        Some(draft.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    // The linked subject cannot impersonate their manager, nor set their own goals.
    let (status, _) = send(
        &router,
        "PUT",
        &manager_path,
        Some(&f.subject),
        Some(draft.clone()),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, refused) = send(
        &router,
        "PUT",
        &format!("{SUBJECTS}/{subject_id}/goals"),
        Some(&f.subject),
        Some(json!({"goals": [{"title": "Own goal", "metric_kind": "KPI", "target_label": "Done", "weight_pct": 100}]})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{refused}");
    // A member without users.employee_id fails closed for either kind.
    let (status, _) = send(&router, "PUT", &self_path, Some(&f.unlinked), Some(draft)).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let (status, saved) = send(
        &router,
        "PUT",
        &self_path,
        Some(&f.subject),
        Some(json!({"grade": "A", "evidence_links": []})),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::OK,
        "linked subject self review: {saved}"
    );
    assert_eq!(saved["kind"], "SELF");
    let (status, saved) = send(
        &router,
        "PUT",
        &manager_path,
        Some(&f.manager),
        Some(json!({"grade": "A", "evidence_links": [{"object_kind": "KPI", "object_ref": "KPI-identity", "label": "identity proof"}]})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "linked manager review: {saved}");
    assert_eq!(saved["kind"], "MANAGER");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn identity_relinks_serialize_submit_detail_and_review_authorship(pool: PgPool) {
    let f = Fixture::new(&pool).await;
    let router = f.router(&pool).await;

    let (_, cycle) = send(
        &router,
        "POST",
        CYCLES,
        Some(&f.admin),
        Some(json!({"name": "신원 잠금", "kind": "REGULAR", "period_label": "2026-Q4", "due_date": "2026-12-31"})),
    )
    .await;
    let cycle_id = cycle["id"].as_str().unwrap();
    let (_, subject) = send(
        &router,
        "POST",
        SUBJECTS,
        Some(&f.admin),
        Some(json!({"cycle_id": cycle_id, "employee_id": f.employee_a, "manager_user_id": f.manager_id})),
    )
    .await;
    let subject_id = subject["id"].as_str().unwrap().to_owned();
    let (_, _) = send(
        &router,
        "PUT",
        &format!("{SUBJECTS}/{subject_id}/goals"),
        Some(&f.manager),
        Some(json!({"goals": [{"title": "신원 잠금", "metric_kind": "KPI", "target_label": "완료", "weight_pct": 100}]})),
    )
    .await;
    let (status, _) = send(
        &router,
        "POST",
        &format!("{CYCLES}/{cycle_id}/open"),
        Some(&f.admin),
        None,
    )
    .await;
    assert_eq!(status, StatusCode::OK);

    // A relink transaction holds a lock that conflicts with the account lock a
    // reviewer read takes. The request cannot observe the pre-unlink
    // relationship and then load a body after the unlink commits.
    let mut relink = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE")
        .bind(*f.subject_user_id.as_uuid())
        .fetch_one(&mut *relink)
        .await
        .unwrap();
    let relink_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *relink)
        .await
        .unwrap();
    let detail_router = router.clone();
    let detail_token = f.subject.clone();
    let detail_path = format!("{SUBJECTS}/{subject_id}");
    let detail = tokio::spawn(async move {
        send(
            &detail_router,
            "GET",
            &detail_path,
            Some(&detail_token),
            None,
        )
        .await
    });
    await_actor_identity_lock_wait(&pool, relink_pid).await;
    sqlx::query("UPDATE users SET employee_id = NULL WHERE id = $1")
        .bind(*f.subject_user_id.as_uuid())
        .execute(&mut *relink)
        .await
        .unwrap();
    relink.commit().await.unwrap();
    let (status, _) = detail.await.unwrap();
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Restore the canonical link, then prove the same serialization protects
    // the review write itself: a relink that wins the lock race leaves no
    // authored review behind.
    link_user_employee(&pool, OrgId::one(), f.subject_user_id, f.employee_a).await;
    let mut unlink = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE")
        .bind(*f.subject_user_id.as_uuid())
        .fetch_one(&mut *unlink)
        .await
        .unwrap();
    let unlink_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *unlink)
        .await
        .unwrap();
    let write_router = router.clone();
    let write_token = f.subject.clone();
    let write_path = format!("{SUBJECTS}/{subject_id}/reviews/self");
    let write = tokio::spawn(async move {
        send(
            &write_router,
            "PUT",
            &write_path,
            Some(&write_token),
            Some(json!({"grade": "A", "evidence_links": []})),
        )
        .await
    });
    await_actor_identity_lock_wait(&pool, unlink_pid).await;
    sqlx::query("UPDATE users SET employee_id = NULL WHERE id = $1")
        .bind(*f.subject_user_id.as_uuid())
        .execute(&mut *unlink)
        .await
        .unwrap();
    unlink.commit().await.unwrap();
    let (status, _) = write.await.unwrap();
    assert_eq!(status, StatusCode::NOT_FOUND);
    let authored: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM evaluation_reviews WHERE subject_id = $1 AND kind = 'SELF'",
    )
    .bind(Uuid::parse_str(&subject_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(authored, 0, "unlinked actor must not author a review");

    // Task discovery is an authorization result too. It must take the same
    // update-conflicting canonical identity lock before deciding whether this
    // caller has SELF work, so an unlink that wins the race cannot leak a
    // stale task into the response.
    link_user_employee(&pool, OrgId::one(), f.subject_user_id, f.employee_a).await;
    let mut task_unlink = pool.begin().await.unwrap();
    sqlx::query("SELECT id FROM users WHERE id = $1 FOR NO KEY UPDATE")
        .bind(*f.subject_user_id.as_uuid())
        .fetch_one(&mut *task_unlink)
        .await
        .unwrap();
    let task_unlink_pid: i32 = sqlx::query_scalar("SELECT pg_backend_pid()")
        .fetch_one(&mut *task_unlink)
        .await
        .unwrap();
    let task_router = router.clone();
    let task_token = f.subject.clone();
    let tasks = tokio::spawn(async move {
        send(
            &task_router,
            "GET",
            "/api/v1/evaluation/my-tasks",
            Some(&task_token),
            None,
        )
        .await
    });
    await_actor_identity_lock_wait(&pool, task_unlink_pid).await;
    sqlx::query("UPDATE users SET employee_id = NULL WHERE id = $1")
        .bind(*f.subject_user_id.as_uuid())
        .execute(&mut *task_unlink)
        .await
        .unwrap();
    task_unlink.commit().await.unwrap();
    let (status, task_page) = tasks.await.unwrap();
    assert_eq!(status, StatusCode::OK);
    assert_eq!(task_page["items"], json!([]));
}

/// Wait for an update-conflicting account identity lock blocked by this exact
/// relink transaction in PostgreSQL's lock graph before committing the unlink.
async fn await_actor_identity_lock_wait(pool: &PgPool, relink_pid: i32) {
    for _ in 0..512 {
        let waiting: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM pg_stat_activity a \
               WHERE $1 = ANY(pg_blocking_pids(a.pid)) \
                 AND (a.query LIKE '%SELECT employee_id FROM users WHERE id = $1 FOR %' \
                   OR a.query LIKE '%SELECT is_active FROM users WHERE id = $1 AND org_id = $2 FOR NO KEY UPDATE%') \
             )",
        )
        .bind(relink_pid)
        .fetch_one(pool)
        .await
        .unwrap();
        if waiting {
            return;
        }
        tokio::task::yield_now().await;
    }
    panic!("request did not reach the canonical actor identity lock");
}

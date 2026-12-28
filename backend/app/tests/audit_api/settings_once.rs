// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

/// The next release writes the default settings once and names them in the row; whoever reads it sees no difference.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_row_of_the_next_release_reads_like_one_of_this(pool: PgPool) {
    let signing_key = SigningKey::generate();
    let private_pem = signing_key.to_pkcs8_pem(LineEnding::LF).unwrap();
    let public_key_pem = signing_key
        .verifying_key()
        .to_public_key_pem(LineEnding::LF)
        .unwrap();
    let user = UserId::new();
    let branch = seed_branch(&pool, "Settings Region", "Settings Branch")
        .await
        .unwrap();
    seed_user_with_branch(&pool, user, "SUPER_ADMIN", branch)
        .await
        .unwrap();
    let token = issue_token(
        &pool,
        private_pem.as_bytes(),
        public_key_pem.as_bytes(),
        user,
        vec!["SUPER_ADMIN".to_owned()],
        vec![branch],
    )
    .await
    .unwrap();
    let event = AuditEvent::new(
        Some(user),
        AuditAction::new("work_order.view").unwrap(),
        "work_order",
        "this",
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_branch(branch)
    .with_org(OrgId::one());
    console_platform_db::with_audit(&pool, event, |_tx| {
        Box::pin(async { Ok::<_, console_platform_db::DbError>(()) })
    })
    .await
    .unwrap();
    sqlx::query(
        "WITH split AS (
             SELECT a.id, jsonb_object_agg(key, value) FILTER (WHERE value #>> '{}' LIKE 'sha256:%') AS defaults,
                    COALESCE(jsonb_object_agg(key, value) FILTER (WHERE value #>> '{}' NOT LIKE 'sha256:%'), '{}') AS own
               FROM audit_events a, jsonb_each(a.decision_snapshot) WHERE a.target_id = 'this' GROUP BY a.id)
         INSERT INTO audit_events (org_id, actor, action, target_type, target_id, branch_id, trace_id, span_id, occurred_at,
                 source, change_mode, actor_kind, outcome, row_hash_version, decision_snapshot, setting_set)
         SELECT org_id, actor, action, target_type, 'next', branch_id, trace_id, span_id, occurred_at,
                source, change_mode, actor_kind, outcome, row_hash_version, split.own, audit_setting_set(split.defaults)
           FROM audit_events a JOIN split USING (id)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let (short, versions): (Value, Value) = sqlx::query_as(
        "SELECT n.decision_snapshot, t.decision_snapshot FROM audit_events n, audit_events t WHERE n.target_id = 'next' AND t.target_id = 'this'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(short.as_object().unwrap().len() < 10);
    assert!(versions.as_object().unwrap().len() > 100);

    let service = build_router(app_state(pool.clone(), public_key_pem).unwrap());
    let request = Request::builder()
        .uri("/api/audit?target_type=work_order")
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .body(Body::empty())
        .unwrap();
    let response = service.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    let items = body["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    for item in items {
        assert_eq!(item["decision_snapshot"], versions, "{}", item["target_id"]);
    }
}

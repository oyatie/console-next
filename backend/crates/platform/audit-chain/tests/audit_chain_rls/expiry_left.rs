// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the daily job leaves alone, and what it does with companies that are gone.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_row_that_someone_still_needs_stays_whole(owner: PgPool) {
    let c = Company::new(owner).await;
    let id = c.looked(TWO_YEARS).await;
    let finding = "INSERT INTO governance_findings (org_id, detector_id, entity_type, entity_id, source_audit_event_id,
        score, severity, evidence, detected_at) VALUES ($1, 'test.finding', 'audit_event', 'x', $2, 1, 'HIGH', '{}', now())";
    let review = "INSERT INTO audit_events (org_id, action, target_type, target_id, after_snap, trace_id, span_id, occurred_at)
        SELECT $1, 'access_log_review.start', 'access_log_review', 'tenant:month', jsonb_build_object('period',
            jsonb_build_object('from', created_at - interval '1 day', 'to', created_at + interval '1 day')),
            repeat('a', 32), repeat('b', 16), now() FROM audit_events WHERE id = $2";
    let hold = "SELECT audit_legal_hold_place($1, 'CASE-1', 'preservation order', 'investigation',
        (SELECT actor FROM audit_events WHERE id = $2), repeat('a', 32)::char(32), repeat('b', 16)::char(16), now())";
    let longer = "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code)
        SELECT $1, 'audit.access_log.retention', '3', actor, 'test' FROM audit_events WHERE id = $2";
    for (needed, settled) in [
        (finding, "UPDATE governance_findings SET status = 'REVIEWED', reviewed_by = (SELECT actor FROM audit_events
            WHERE id = $1), reviewed_at = now()"),
        (review, "INSERT INTO audit_events (org_id, action, target_type, target_id, trace_id, span_id, occurred_at)
            SELECT org_id, 'access_log_review.complete', 'access_log_review', 'tenant:month', repeat('a', 32),
                repeat('b', 16), now() FROM audit_events WHERE id = $1"),
        (hold, "UPDATE docs_evidence_legal_holds SET status = 'RELEASED', release_reason = 'closed',
            released_by = (SELECT actor FROM audit_events WHERE id = $1), released_at = now()"),
        (longer, "DELETE FROM tenant_setting_overrides WHERE org_id = (SELECT org_id FROM audit_events WHERE id = $1)"),
    ] {
        sqlx::query(needed).bind(c.id).bind(id).execute(&c.owner).await.unwrap();
        assert_eq!(c.empty().await, 0, "{needed}");
        assert!(c.whole(id).await);
        owner_tamper_uuid(&c.owner, settled, id).await;
    }
    assert_eq!(c.empty().await, 1);
}

/// Every company shares the database: a batch costs the same whether 500 rows are due or a million.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_long_backlog_makes_no_batch_dearer(owner: PgPool) {
    let c = Company::new(owner).await;
    let due = c.looked(TWO_YEARS).await;
    let mut tx = c.owner.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO audit_events (org_id, action, target_type, target_id, after_snap, trace_id, span_id, occurred_at, created_at)
         SELECT org_id, action, target_type, n::text, after_snap, trace_id, span_id, occurred_at, created_at
           FROM audit_events, generate_series(1, 1500) n WHERE id = $1",
    )
    .bind(due)
    .execute(&mut *tx)
    .await
    .unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true), set_config('track_functions', 'all', true)")
        .bind(c.id.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let batch: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_rows_due('audit.access_log.retention', 500)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let asked: i64 = sqlx::query_scalar(
        "SELECT calls FROM pg_stat_xact_user_functions WHERE funcname = 'audit_row_held'",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!((batch, asked), (500, 500));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_sealed_chain_without_its_signer_is_left_whole(owner: PgPool) {
    let c = Company::new(owner).await;
    let id = c.looked(TWO_YEARS).await;
    c.seal().await;
    let anchors = std::collections::BTreeMap::from([("external:down".to_owned(), vec![0; 32])]);
    let down: Arc<dyn SealSigner> = Arc::new(
        ExternalSealSigner::new(
            "external:down".to_owned(),
            Arc::new(UnreachableCustody),
            anchors,
        )
        .unwrap(),
    );
    for signer in [None, Some(&down)] {
        empty_expired_rows(&c.rt, c.org(), signer)
            .await
            .unwrap_err();
        let mut waiting = everyone(&c.rt).await.unwrap();
        empty_next(&c.rt, signer, &mut waiting).await;
        assert!(waiting.is_empty(), "tried again the next day");
        assert!(c.whole(id).await);
    }
    assert_eq!(c.verdict().await, ChainReportKind::Ok);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_sealed_only_later_is_sealed_as_it_is_then(owner: PgPool) {
    let c = Company::new(owner).await;
    let (first, second) = (c.looked(TWO_YEARS).await, c.looked(TWO_YEARS).await);
    let emptied = empty_expired_rows(&c.rt, c.org(), None).await.unwrap();
    assert_eq!(emptied, (2, false));
    let third = c.looked(TWO_YEARS).await;
    assert_eq!(c.empty().await, 1);
    for id in [first, second, third] {
        assert!(!c.whole(id).await);
    }
    c.seal().await;
    assert_eq!(c.verdict().await, ChainReportKind::Ok);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_rows_of_an_erased_company_are_emptied_on_their_own_date(owner: PgPool) {
    let c = Company::new(owner).await;
    let (due, later) = (c.looked(THREE_YEARS).await, c.looked(TWO_YEARS).await);
    // What a removal leaves: rows of a company that is no more, and how long it had to keep them.
    let mut tx = c.owner.begin().await.unwrap();
    tamper_prelude(&mut tx).await;
    sqlx::query(
        "WITH removed AS (INSERT INTO removed_companies (company_id, access_log_years, permission_change_years)
                 VALUES (gen_random_uuid(), 3, 3) RETURNING company_id)
         UPDATE audit_events SET org_id = company_id FROM removed WHERE id = ANY($1)",
    )
    .bind([due, later])
    .execute(&mut *tx)
    .await
    .unwrap();
    // More than one batch: the rest waits for the next tick.
    sqlx::query(
        "INSERT INTO audit_events (org_id, action, target_type, target_id, trace_id, span_id, occurred_at, created_at)
         SELECT org_id, action, target_type, n::text, trace_id, span_id, occurred_at, created_at
           FROM audit_events, generate_series(1, 500) n WHERE id = $1",
    )
    .bind(due)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    let mut waiting = everyone(&c.rt).await.unwrap();
    empty_next(&c.rt, Some(&c.signer), &mut waiting).await;
    assert_eq!(waiting, [None]);
    empty_next(&c.rt, Some(&c.signer), &mut waiting).await;
    assert!(waiting.is_empty());
    assert!(!c.whole(due).await);
    assert!(c.whole(later).await);
    let told: Vec<Value> = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'audit.rows.emptied' ORDER BY created_at",
    )
    .bind(*OrgId::platform().as_uuid())
    .fetch_all(&c.owner)
    .await
    .unwrap();
    assert_eq!(told, [json!({"rows": 500}), json!({"rows": 1})]);
}

/// The only way to empty a row is the job's function, and that takes no row before its time.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_young_row_cannot_be_emptied(owner: PgPool) {
    let c = Company::new(owner).await;
    let id = c.looked(700).await;
    let mut tx = c.rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(c.id.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let refused = sqlx::query("SELECT audit_empty_rows('audit.access_log.retention', ARRAY[$1])")
        .bind(id)
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert!(refused.to_string().contains("not past its retention"));
    drop(tx);
    let mut tx = c.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL app.audit_empty = 'on'")
        .execute(&mut *tx)
        .await
        .unwrap();
    let refused =
        sqlx::query("UPDATE audit_events SET ip = NULL, emptied_at = now() WHERE id = $1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .unwrap_err();
    assert!(refused.to_string().contains("append-only"));
}

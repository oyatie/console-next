// SPDX-License-Identifier: LicenseRef-Proprietary
//! What one day of the job costs, and that one company's trouble stays its own.
use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

/// As many full rows as asked for, all like the given one.
async fn copies(c: &Company, id: Uuid, rows: i32) {
    let mut tx = c.owner.begin().await.unwrap();
    tamper_prelude(&mut tx).await;
    sqlx::query(
        "INSERT INTO audit_events (org_id, actor, actor_display, action, target_type, target_id, before_snap, after_snap,
                trace_id, span_id, occurred_at, created_at, decision_snapshot, row_hash_version)
         SELECT org_id, actor, actor_display, action, target_type, n::text, before_snap, after_snap,
                trace_id, span_id, occurred_at, created_at, decision_snapshot, row_hash_version
           FROM audit_events, generate_series(1, $2) n WHERE id = $1",
    )
    .bind(id)
    .bind(rows)
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn left(c: &Company) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE emptied_at IS NULL AND created_at < now() - interval '1 year'")
        .fetch_one(&c.owner)
        .await
        .unwrap()
}

/// The write-ahead log of every customer lies in the paid backup: an emptied row stays on its page, so that
/// no index gets a page image for it, and what the row keeps outside its page is not written again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_emptied_row_writes_neither_indexes_nor_its_large_values(owner: PgPool) {
    let c = Company::new(owner).await;
    let first = c.looked(TWO_YEARS).await;
    copies(&c, first, 600).await;
    let toast = "SELECT pg_relation_size((SELECT reltoastrelid FROM pg_class WHERE oid = 'audit_events'::regclass))";
    let before: i64 = sqlx::query_scalar(toast).fetch_one(&c.owner).await.unwrap();
    // One connection, whose own count of moved rows needs no wait for the statistics.
    let mut conn = c.owner.acquire().await.unwrap();
    let mut moved = (0_i64, 0_i64);
    for _ in 0..3 {
        sqlx::query("BEGIN").execute(&mut *conn).await.unwrap();
        sqlx::query("SELECT set_config('app.current_org', $1, true)")
            .bind(c.id.to_string())
            .execute(&mut *conn)
            .await
            .unwrap();
        sqlx::query("SELECT audit_empty_rows('audit.access_log.retention', ARRAY(SELECT id FROM audit_rows_due('audit.access_log.retention', 500)))")
            .execute(&mut *conn)
            .await
            .unwrap();
        let (all, stayed): (i64, i64) = sqlx::query_as(
            "SELECT n_tup_upd, n_tup_hot_upd FROM pg_stat_xact_user_tables WHERE relname = 'audit_events'",
        )
        .fetch_one(&mut *conn)
        .await
        .unwrap();
        moved = (moved.0 + all, moved.1 + stayed);
        sqlx::query("COMMIT").execute(&mut *conn).await.unwrap();
    }
    drop(conn);
    assert!(moved.0 >= 300, "{moved:?}");
    assert_eq!(moved.0, moved.1, "a row left its page");
    let after: i64 = sqlx::query_scalar(toast).fetch_one(&c.owner).await.unwrap();
    // Three batches; the versions of one row alone are larger than a page.
    assert!(after - before < 100 * 8192, "{before} {after}");
}

/// A month under review holds its rows back; who holds one is read once, not once for each of them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn many_held_rows_make_no_batch_dearer(owner: PgPool) {
    let c = Company::new(owner).await;
    let held = c.looked(TWO_YEARS + 60).await;
    copies(&c, held, 1500).await;
    let review = c.row("access_log_review.start", json!({}), 1).await;
    owner_tamper_uuid(
        &c.owner,
        "UPDATE audit_events SET after_snap = jsonb_build_object('period', jsonb_build_object('from', now() - interval '800 days', 'to', now() - interval '760 days')) WHERE id = $1",
        review,
    )
    .await;
    c.looked(TWO_YEARS).await;
    let mut tx = c.owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(c.id.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let due: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_rows_due('audit.access_log.retention', 500)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let asked: i64 = sqlx::query_scalar(
        "SELECT sum(COALESCE(seq_scan, 0) + COALESCE(idx_scan, 0))::bigint FROM pg_stat_xact_user_tables
          WHERE relname IN ('governance_findings', 'compliance_evidence_bindings', 'audit_events')",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    assert_eq!(due, 1);
    assert!(asked < 10, "{asked}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_days_limit_holds_for_all_companies_together(owner: PgPool) {
    let c = Company::new(owner).await;
    let first = c.looked(TWO_YEARS).await;
    copies(&c, first, 9).await;
    seed_tenant(&c.owner, ORG_B, "B").await;
    let other = c.looked(TWO_YEARS).await;
    owner_tamper_uuid(
        &c.owner,
        "UPDATE audit_events SET org_id = '22222222-2222-2222-2222-222222222222' WHERE id = $1",
        other,
    )
    .await;
    let mut waiting = vec![Some(c.org()), Some(OrgId::from_uuid(ORG_B)), None];
    let mut today = 1;
    empty_next(&c.rt, Some(&c.signer), &mut waiting, &mut today).await;
    assert_eq!(today, 0);
    assert_eq!(waiting.len(), 3, "everyone waits for the next day");
    let untouched = left(&c).await;
    empty_next(&c.rt, Some(&c.signer), &mut waiting, &mut today).await;
    assert_eq!(left(&c).await, untouched);
    assert!(c.whole(other).await);
    c.day().await;
    assert_eq!(left(&c).await, 0);
}

struct PanicsOnce(Arc<dyn SealSigner>, AtomicBool);

impl SealSigner for PanicsOnce {
    fn key_ref(&self) -> &str {
        self.0.key_ref()
    }

    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, SealSignError> {
        assert!(self.1.swap(true, Ordering::SeqCst), "the signer broke down");
        self.0.sign(message)
    }

    fn verify(&self, message: &[u8], signature: &[u8], key: &str) -> Result<bool, SealSignError> {
        self.0.verify(message, signature, key)
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_panic_in_one_company_stops_no_other(owner: PgPool) {
    let c = Company::new(owner).await;
    let (first, other) = (c.looked(TWO_YEARS).await, c.looked(TWO_YEARS).await);
    seed_tenant(&c.owner, ORG_B, "B").await;
    owner_tamper_uuid(
        &c.owner,
        "UPDATE audit_events SET org_id = '22222222-2222-2222-2222-222222222222' WHERE id = $1",
        other,
    )
    .await;
    let signer: Arc<dyn SealSigner> =
        Arc::new(PanicsOnce(c.signer.clone(), AtomicBool::new(false)));
    let mut waiting = vec![Some(c.org()), Some(OrgId::from_uuid(ORG_B))];
    empty_next(&c.rt, Some(&signer), &mut waiting, &mut ROWS_A_DAY.clone()).await;
    assert_eq!(waiting, [Some(OrgId::from_uuid(ORG_B))]);
    assert!(c.whole(first).await, "tried again the next day");
    assert!(!c.whole(other).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_gauge_counts_the_days_the_oldest_row_waits(owner: PgPool) {
    let c = Company::new(owner).await;
    let overdue = async || -> i32 {
        sqlx::query_scalar("SELECT audit_rows_overdue_days()")
            .fetch_one(&c.rt)
            .await
            .unwrap()
    };
    c.looked(700).await;
    assert_eq!(overdue().await, 0);
    let waiting = c.looked(TWO_YEARS).await;
    assert!((9..=11).contains(&overdue().await));
    c.empty().await;
    assert_eq!(overdue().await, 0);
    // The same row, left by a company that is gone.
    owner_tamper_uuid(
        &c.owner,
        "WITH removed AS (INSERT INTO removed_companies (company_id, access_log_years, permission_change_years)
             VALUES (gen_random_uuid(), 2, 3) RETURNING company_id)
         UPDATE audit_events SET emptied_at = NULL, org_id = company_id FROM removed WHERE id = $1",
        waiting,
    )
    .await;
    assert!((9..=11).contains(&overdue().await));
}

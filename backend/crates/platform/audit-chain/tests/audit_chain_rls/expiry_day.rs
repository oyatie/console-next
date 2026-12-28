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

/// Updates, those that stayed on their page, and reads of what a batch asks. The numbers also hold what this
/// connection did shortly before, so a test takes the difference.
async fn table_work(conn: &mut sqlx::PgConnection) -> (i64, i64, i64) {
    sqlx::query_as(
        "SELECT sum(n_tup_upd) FILTER (WHERE relname = 'audit_events')::bigint,
                sum(n_tup_hot_upd) FILTER (WHERE relname = 'audit_events')::bigint,
                sum(COALESCE(seq_scan, 0) + COALESCE(idx_scan, 0))::bigint FROM pg_stat_xact_user_tables
          WHERE relname IN ('governance_findings', 'compliance_evidence_bindings', 'audit_events')",
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

/// One batch: what it counts against the day, how many rows it changed, and how many of those stayed on their page.
async fn batch(c: &Company) -> (i64, i64, i64) {
    let mut tx = c.owner.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(c.id.to_string())
        .execute(&mut *tx)
        .await
        .unwrap();
    let before = table_work(&mut tx).await;
    let counted: i32 = sqlx::query_scalar(
        "SELECT counted FROM audit_empty_rows('audit.access_log.retention',
             ARRAY(SELECT id FROM audit_rows_due('audit.access_log.retention', 500)))",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let after = table_work(&mut tx).await;
    tx.commit().await.unwrap();
    (i64::from(counted), after.0 - before.0, after.1 - before.1)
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
    for _ in 0..3 {
        let (counted, all, stayed) = batch(&c).await;
        assert!(all > 0);
        assert_eq!((counted, stayed), (all, all), "a row left its page");
    }
    let after: i64 = sqlx::query_scalar(toast).fetch_one(&c.owner).await.unwrap();
    assert_eq!(after, before);
}

/// Indexes name `after_snap`, so such a row cannot stay on its page: the day's limit has to know.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_row_that_loses_a_name_in_its_values_counts_as_ten(owner: PgPool) {
    let c = Company::new(owner).await;
    let named = json!({"self_read": false, "note": "for Morgan Lee"});
    let first = c.row("employee.read", named, TWO_YEARS).await;
    copies(&c, first, 20).await;
    let (counted, all, stayed) = batch(&c).await;
    assert!(all > 0);
    assert_eq!((counted, stayed), (all * 10, 0));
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
        "UPDATE audit_events SET after_snap = jsonb_build_object('period', jsonb_build_object('from', now() - interval '810 days', 'to', now() - interval '760 days')) WHERE id = $1",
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
    let before = table_work(&mut tx).await;
    let due: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_rows_due('audit.access_log.retention', 500)",
    )
    .fetch_one(&mut *tx)
    .await
    .unwrap();
    let asked = table_work(&mut tx).await.2 - before.2;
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
    let overdue = async || overdue_days(&c.rt).await.unwrap();
    c.looked(700).await;
    assert_eq!(overdue().await, 0);
    let waiting = c.looked(TWO_YEARS).await;
    assert!((9..=11).contains(&overdue().await));
    let ours = async || -> Option<(i32, i32)> {
        sqlx::query_as("SELECT * FROM platform_audit_rows_late($1)")
            .bind(c.id)
            .fetch_optional(&c.rt)
            .await
            .unwrap()
    };
    let (late, left) = ours().await.expect("our own pages name the customer");
    assert!((9..=11).contains(&late));
    assert_eq!(left, 1);
    // A mark that passed over the row does not hide it.
    sqlx::query(
        "INSERT INTO audit_expiry_marks VALUES ($1, true, 'audit.access_log.retention', now())",
    )
    .bind(c.id)
    .execute(&c.owner)
    .await
    .unwrap();
    assert_eq!(c.empty().await, 0);
    assert!((9..=11).contains(&overdue().await));
    sqlx::query("DELETE FROM audit_expiry_marks")
        .execute(&c.owner)
        .await
        .unwrap();
    c.empty().await;
    assert_eq!(overdue().await, 0);
    assert_eq!(ours().await, None);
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

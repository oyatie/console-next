// SPDX-License-Identifier: LicenseRef-Proprietary
//! A row that names its default settings by their checksum is sealed as if it held them itself.
use super::*;

/// The form the next release writes: the defaults once under their checksum, what the company set in the row.
const SHORTER: &str = "WITH split AS (
        SELECT a.id, COALESCE(jsonb_object_agg(key, value) FILTER (WHERE value #>> '{}' LIKE 'sha256:%'), '{}') AS defaults,
               COALESCE(jsonb_object_agg(key, value) FILTER (WHERE value #>> '{}' NOT LIKE 'sha256:%'), '{}') AS own
          FROM audit_events a, jsonb_each(a.decision_snapshot) WHERE a.id = $1 GROUP BY a.id)
    UPDATE audit_events a SET setting_set = audit_setting_set(split.defaults), decision_snapshot = split.own
      FROM split WHERE a.id = split.id";

async fn defaults_in_the_row(c: &Company, id: Uuid) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM audit_events, jsonb_object_keys(decision_snapshot) WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&c.owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_seal_covers_both_forms_of_a_row_alike(owner: PgPool) {
    let c = Company::new(owner).await;
    let set = "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) VALUES ($1, 'audit.access_log.retention', '3', $2, 'test')";
    sqlx::query(set)
        .bind(c.id)
        .bind(c.user)
        .execute(&c.owner)
        .await
        .unwrap();
    let (old, new) = (c.looked(20).await, c.looked(10).await);
    assert!(defaults_in_the_row(&c, old).await > 100);
    owner_tamper_uuid(&c.owner, SHORTER, new).await;
    assert!(defaults_in_the_row(&c, new).await < 10);
    c.seal().await;
    assert_eq!(c.verdict().await, ChainReportKind::Ok);

    // Sealed in the old form, read in the new one, and the other way round.
    owner_tamper_uuid(&c.owner, SHORTER, old).await;
    assert_eq!(c.verdict().await, ChainReportKind::Ok);
    let longer = "UPDATE audit_events SET setting_set = NULL, decision_snapshot = audit_decision(setting_set, decision_snapshot) WHERE id = $1";
    owner_tamper_uuid(&c.owner, longer, new).await;
    assert_eq!(c.verdict().await, ChainReportKind::Ok);

    for change in [
        "UPDATE audit_events SET setting_set = audit_setting_set('{}') WHERE id = $1",
        "UPDATE audit_events SET setting_set = NULL WHERE id = $1",
    ] {
        owner_tamper_uuid(&c.owner, change, old).await;
        assert_eq!(
            c.verdict().await,
            ChainReportKind::BatchHashMismatch,
            "{change}"
        );
        let back = "UPDATE audit_events a SET setting_set = s.digest FROM audit_setting_sets s WHERE a.id = $1 AND s.versions <> '{}'";
        owner_tamper_uuid(&c.owner, back, old).await;
        assert_eq!(c.verdict().await, ChainReportKind::Ok);
    }
    // Without its set a row says nothing about its settings, and the seal shows it.
    owner_tamper_uuid(
        &c.owner,
        "DELETE FROM audit_setting_sets WHERE $1 IS NOT NULL",
        old,
    )
    .await;
    assert_eq!(c.verdict().await, ChainReportKind::BatchHashMismatch);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_short_row_is_emptied_like_any_other(owner: PgPool) {
    let c = Company::new(owner).await;
    let id = c.looked(TWO_YEARS).await;
    owner_tamper_uuid(&c.owner, SHORTER, id).await;
    c.seal().await;
    assert_eq!(c.empty().await, 1);
    assert!(!c.whole(id).await);
    assert_eq!(c.verdict().await, ChainReportKind::Ok);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_running_worker_leaves_the_set_the_next_release_asks_for(owner: PgPool) {
    let c = Company::new(owner).await;
    let stored = "SELECT array_agg((SELECT count(*) FROM jsonb_object_keys(versions))) FROM audit_setting_sets";
    let worker = console_platform_audit_chain::spawn(c.rt.clone(), None);
    let mut sizes = None;
    for _ in 0..100 {
        sizes = sqlx::query_scalar::<_, Option<Vec<i64>>>(stored)
            .fetch_one(&c.owner)
            .await
            .unwrap();
        if sizes.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    worker.shutdown();
    assert!(
        matches!(sizes.as_deref(), Some([versions]) if *versions > 100),
        "{sizes:?}"
    );
}

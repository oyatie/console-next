// SPDX-License-Identifier: LicenseRef-Proprietary
//! A start-over job that cannot finish ends failed, with nothing changed. Synthetic data.

use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::importer;
use crate::setup_org::{ENTITIES, PLACED, count, dry, roster};

/// A job that cannot finish ends failed with its reason and one audit event, nothing changed: here
/// the tenant went live between the request and the driver.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_job_that_cannot_finish_ends_failed_with_nothing_changed(pool: PgPool) {
    let i = importer(pool).await;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    let principal = serde_json::to_value(&i.f.principal).unwrap();
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO setup_resets (org_id, state, counts, requested_by, principal) \
         VALUES ($1, 'queued', '{}', $2, $3) RETURNING id",
    )
    .bind(i.org())
    .bind(*i.f.principal.user_id.as_uuid())
    .bind(principal)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    i.operating().await;
    let stopped =
        i.f.hr
            .drive_setup_reset(i.f.principal.org_id, id)
            .await
            .unwrap_err();
    assert_eq!(stopped.code, "phase_not_setup");
    let (state, code): (String, Option<String>) =
        sqlx::query_as("SELECT state, error->>'code' FROM setup_resets WHERE id = $1")
            .bind(id)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    assert_eq!(
        (state.as_str(), code.as_deref()),
        ("failed", Some("phase_not_setup"))
    );
    let audited = count(
        &i,
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'org.setup_reset' \
           AND after_snap->>'state' = 'failed'",
    )
    .await;
    assert_eq!(audited, 1);
    assert_eq!(
        (count(&i, ENTITIES).await, count(&i, PLACED).await),
        (2, 4),
        "nothing removed"
    );
}

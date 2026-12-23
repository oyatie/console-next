// SPDX-License-Identifier: LicenseRef-Proprietary
//! A start over removes what its dialog showed, or nothing: the request carries the counts the
//! dialog read, and counts that changed since (another admin's import landed) are refused with
//! nothing queued or removed; the counts read again start it. Synthetic data.

use console_hr_adapter_postgres::setup_reset::{SetupResetCounts, SetupResetRequest};
use sqlx::PgPool;
use uuid::Uuid;

use crate::setup_org::{count, dry, roster};
use crate::setup_start_over::importer;

const STANDING: &str = "SELECT count(*) FROM employees WHERE org_id = $1 AND voided_at IS NULL";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn counts_that_changed_since_the_dialog_read_them_are_refused_with_nothing_removed(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let hr = &i.f.hr;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    let shown = hr.setup_reset_view(&i.f.principal).await.unwrap().counts;
    // Another admin's import lands between the dialog's read and the click.
    let (more, plan) = dry(&i, "more.xlsx", &roster(5)).await;
    i.apply(more, &plan.dry_run_digest).await.unwrap();
    let refused = hr
        .start_setup_reset(i.f.principal.clone(), shown)
        .await
        .unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (409, "setup_start_over_counts_changed")
    );
    assert_eq!(
        (
            count(&i, "SELECT count(*) FROM setup_resets WHERE org_id = $1").await,
            count(&i, STANDING).await,
        ),
        (0, 8),
        "nothing queued, nobody removed"
    );
    // The dialog reads the counts again; those start it.
    let fresh = hr.setup_reset_view(&i.f.principal).await.unwrap().counts;
    assert_eq!((fresh.runs, fresh.people), (2, 8));
    let job = hr
        .start_setup_reset(i.f.principal.clone(), fresh)
        .await
        .unwrap();
    assert_eq!(
        (job.state.as_str(), job.counts),
        ("done", fresh),
        "{:?}",
        job.error
    );
    assert_eq!(count(&i, STANDING).await, 0);
}

/// The job itself removes what its request counted, or nothing: counts that changed between the
/// request and the job (a write that got past the queued job's refusal, or a job resumed after a
/// restart) end it failed, with nothing removed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_job_whose_counts_changed_before_it_ran_ends_failed_with_nothing_removed(pool: PgPool) {
    let i = importer(pool).await;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    // Queued when the tenant had no import yet.
    let now =
        i.f.hr
            .setup_reset_view(&i.f.principal)
            .await
            .unwrap()
            .counts;
    let counted = SetupResetCounts { runs: 0, ..now };
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO setup_resets (org_id, state, counts, requested_by, principal) \
         VALUES ($1, 'queued', $2, $3, $4) RETURNING id",
    )
    .bind(i.org())
    .bind(serde_json::json!(counted))
    .bind(*i.f.principal.user_id.as_uuid())
    .bind(serde_json::to_value(&i.f.principal).unwrap())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    let stopped = (i.f.hr)
        .drive_setup_reset(i.f.principal.org_id, id)
        .await
        .unwrap_err();
    assert_eq!(stopped.code, "setup_start_over_counts_changed");
    let state: String = sqlx::query_scalar("SELECT state FROM setup_resets WHERE id = $1")
        .bind(id)
        .fetch_one(&i.owner)
        .await
        .unwrap();
    assert_eq!(
        (state.as_str(), count(&i, STANDING).await),
        ("failed", 4),
        "nothing removed"
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_resumed_reset_cannot_use_revoked_authority(pool: PgPool) {
    let i = importer(pool).await;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    let actor = &i.f.principal;
    let shown = i.f.hr.setup_reset_view(actor).await.unwrap().counts;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO setup_resets (org_id, state, counts, requested_by, principal) \
         VALUES ($1, 'queued', $2, $3, $4) RETURNING id",
    )
    .bind(i.org())
    .bind(serde_json::json!(shown))
    .bind(actor.user_id.as_uuid())
    .bind(serde_json::json!(actor))
    .fetch_one(&i.owner)
    .await
    .unwrap();
    // The tenant must retain a live operator when the original requester loses access.
    sqlx::query(
        "INSERT INTO users (id, org_id, display_name, roles, is_tenant_ops) \
         VALUES ($1, $2, 'Replacement operator', ARRAY['SUPER_ADMIN'], true)",
    )
    .bind(Uuid::new_v4())
    .bind(i.org())
    .execute(&i.owner)
    .await
    .unwrap();
    sqlx::query("UPDATE users SET is_tenant_ops = false WHERE org_id = $1 AND id = $2")
        .bind(i.org())
        .bind(actor.user_id.as_uuid())
        .execute(&i.owner)
        .await
        .unwrap();
    let refused =
        i.f.hr
            .drive_setup_reset(actor.org_id, id)
            .await
            .unwrap_err();
    assert_eq!(refused.status.as_u16(), 403);
    assert_eq!(count(&i, STANDING).await, 4);
    assert_eq!(
        count(
            &i,
            "SELECT count(*) FROM setup_resets WHERE org_id = $1 AND state = 'failed'"
        )
        .await,
        1
    );
    assert_eq!(
        i.f.hr
            .setup_reset_view(actor)
            .await
            .unwrap_err()
            .status
            .as_u16(),
        403
    );
    let refused =
        i.f.hr
            .start_setup_reset(actor.clone(), shown)
            .await
            .unwrap_err();
    assert_eq!(refused.status.as_u16(), 403);
    assert_eq!(
        count(&i, "SELECT count(*) FROM setup_resets WHERE org_id = $1").await,
        1
    );
}

#[test]
fn the_request_names_every_count_and_nothing_else() {
    let full =
        r#"{"runs": 1, "people": 4, "legal_entities": 3, "workplaces": 3, "departments": 2}"#;
    let shown: SetupResetCounts = serde_json::from_str::<SetupResetRequest>(full)
        .unwrap()
        .into();
    assert_eq!(
        shown,
        SetupResetCounts {
            runs: 1,
            people: 4,
            legal_entities: 3,
            workplaces: 3,
            departments: 2
        }
    );
    for refused in [
        "{}",
        r#"{"runs": 1, "people": 4, "legal_entities": 3, "workplaces": 3}"#,
        r#"{"runs": 1, "people": 4, "legal_entities": 3, "workplaces": 3, "departments": 2, "confirm": true}"#,
    ] {
        assert!(
            serde_json::from_str::<SetupResetRequest>(refused).is_err(),
            "{refused}"
        );
    }
}

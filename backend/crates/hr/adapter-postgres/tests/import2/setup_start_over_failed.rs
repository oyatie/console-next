// SPDX-License-Identifier: LicenseRef-Proprietary
//! A start-over job that cannot finish ends failed, with nothing changed; a caller without every
//! door it passes through is refused; a setup write that waited on a starting job is refused.
//! Synthetic data.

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

/// Starting over needs every door it passes through: a holder of the people and department doors
/// without the legal-entity door is refused before anything is queued, on the read and the start.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_caller_without_the_legal_entity_door_cannot_start_over(pool: PgPool) {
    use console_kernel_core::BranchScope;
    use console_platform_authz::{EffectiveFeatureGrant, Feature, PermissionLevel, Role};
    let i = importer(pool).await;
    let mut member = i.f.principal.clone();
    member.roles = [Role::Member].into();
    let grant = |f| EffectiveFeatureGrant::new(f, PermissionLevel::Allow, BranchScope::All);
    let partial = member.with_effective_feature_grants(vec![
        grant(Feature::EmployeeDirectoryManage),
        grant(Feature::OrgUnitManage),
    ]);
    let read = i.f.hr.setup_reset_view(&partial).await.unwrap_err();
    let start = (i.f.hr)
        .start_setup_reset(partial, Default::default())
        .await
        .unwrap_err();
    assert_eq!(
        (read.status, start.status),
        (http::StatusCode::FORBIDDEN, http::StatusCode::FORBIDDEN),
        "{read:?} {start:?}"
    );
    assert_eq!(
        count(&i, "SELECT count(*) FROM setup_resets WHERE org_id = $1").await,
        0
    );
}

/// A setup write that waited on the tenant's phase while a start over was being queued is refused
/// once let through: it asks after its wait, so it sees the job the waited-on transaction queued.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_write_that_waited_on_a_starting_job_is_refused(pool: PgPool) {
    use console_hr_adapter_postgres::registration_void::SetupDeleteRequest;
    let i = importer(pool).await;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    let (person, ..) = i.person("Synthetic Person 1").await;
    let at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(person)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let body: SetupDeleteRequest = serde_json::from_value(serde_json::json!({
        "expected_updated_at": at.format(&time::format_description::well_known::Rfc3339).unwrap(),
    }))
    .unwrap();
    // The start over's transaction between its phase lock and its commit.
    let mut gate = i.owner.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM tenant_phase WHERE org_id = $1 FOR UPDATE")
        .bind(i.org())
        .execute(gate.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO setup_resets (org_id, state, counts, requested_by, principal) \
         VALUES ($1, 'queued', '{}', $2, '{}')",
    )
    .bind(i.org())
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(gate.as_mut())
    .await
    .unwrap();
    let deleting =
        i.f.hr
            .setup_delete_employee(i.f.principal.clone(), person, body);
    let release = async {
        for _ in 0..200 {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity \
                 WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(&i.owner)
            .await
            .unwrap();
            if waiting == 1 {
                return gate.commit().await.unwrap();
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the delete did not wait on the tenant's phase");
    };
    let (deleted, ()) = tokio::join!(deleting, release);
    let refused = deleted.unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (409, "setup_resetting")
    );
    let voided =
        "SELECT count(*) FROM employees WHERE org_id = $1 AND employment_status = 'VOIDED'";
    assert_eq!(count(&i, voided).await, 0);
}

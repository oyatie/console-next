// SPDX-License-Identifier: LicenseRef-Proprietary
//! Start over during setup: one job takes the tenant back to an empty setup. The same roster then
//! plans exactly as it did the first time, its legal entities and workplaces included; a
//! 사업자등록번호 entered by hand can be entered again; a linked sign-in account stays with its
//! grants, unlinked. Refused after go-live, while an import applies or a rollback waits, and while
//! a start over runs, when every setup write is refused too. People and companies are synthetic.

use console_hr_adapter_postgres::setup_reset::{SetupResetCounts, SetupResetJob};
use sqlx::PgPool;
use uuid::Uuid;

use crate::file_place::entity;
use crate::harness::{Importer, importer};
use crate::setup_org::{ENTITIES, PLACED, TEAMS, WORKPLACES, count, dry, roster};

const HAND: (&str, &str, &str) = ("Synthetic Hand Co.", "000211-0006259", "000-81-00071");

/// Starts over and waits for the job to end.
async fn start_over(i: &Importer) -> SetupResetJob {
    let hr = &i.f.hr;
    let queued = hr.start_setup_reset(i.f.principal.clone()).await.unwrap();
    assert_eq!(queued.state, "queued");
    for _ in 0..600 {
        let job: (String,) =
            sqlx::query_as("SELECT state FROM setup_resets WHERE org_id = $1 AND id = $2")
                .bind(i.org())
                .bind(queued.id)
                .fetch_one(&i.owner)
                .await
                .unwrap();
        if job.0 != "queued" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    hr.setup_reset_view(&i.f.principal)
        .await
        .unwrap()
        .job
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn starting_over_empties_setup_and_the_same_roster_plans_as_the_first_time(pool: PgPool) {
    let i = importer(pool).await;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    // A legal entity, its registration and workplace entered by hand.
    entity(&i, HAND, "Hand Site").await;
    // Two records resolved as one person: the pair goes by its own path, the merged one first.
    let (merged, ..) = i.person("Synthetic Person 2").await;
    let (kept, ..) = i.person("Synthetic Person 3").await;
    crate::setup_removal_merge::merge(&i, merged, kept).await;
    // A colleague signs in as one of the imported people.
    let (person, ..) = i.person("Synthetic Person 1").await;
    let account = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO users (id, display_name, roles, org_id, employee_id) \
         VALUES ($1, 'Synthetic Colleague', '{ADMIN}', $2, $3)",
    )
    .bind(account)
    .bind(i.org())
    .bind(person)
    .execute(&i.owner)
    .await
    .unwrap();
    // A linked account shows its person's name; it keeps the name it showed.
    let showed: String = sqlx::query_scalar("SELECT display_name FROM users WHERE id = $1")
        .bind(account)
        .fetch_one(&i.owner)
        .await
        .unwrap();
    let shown = i.f.hr.setup_reset_view(&i.f.principal).await.unwrap();
    let expected = SetupResetCounts {
        runs: 1,
        people: 4,
        legal_entities: 3,
        workplaces: 3,
        departments: 2,
    };
    assert_eq!(shown.counts, expected);
    assert!(shown.job.is_none());

    let job = start_over(&i).await;
    assert_eq!(
        (job.state.as_str(), job.counts, job.progress),
        ("done", expected, expected),
        "{:?}",
        job.error
    );
    assert_eq!(
        (
            count(&i, ENTITIES).await,
            count(&i, WORKPLACES).await,
            count(&i, TEAMS).await,
            count(&i, PLACED).await,
            count(
                &i,
                "SELECT count(*) FROM employees WHERE org_id = $1 AND voided_at IS NULL"
            )
            .await,
            count(
                &i,
                "SELECT count(*) FROM import_column_memory WHERE org_id = $1"
            )
            .await,
            count(
                &i,
                "SELECT count(*) FROM import_value_memory WHERE org_id = $1"
            )
            .await,
        ),
        (0, 0, 0, 0, 0, 0, 0)
    );
    // The account stays, with its role and the name it showed, and no longer names the person.
    let kept: (String, Vec<String>, Option<Uuid>) =
        sqlx::query_as("SELECT display_name, roles, employee_id FROM users WHERE id = $1")
            .bind(account)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    assert_eq!(kept, (showed, vec!["ADMIN".into()], None));
    let audited = count(
        &i,
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action = 'org.setup_reset'",
    )
    .await;
    assert_eq!(audited, 1);

    // The same roster plans as it did the first time: the same organisation to create, the same
    // rows, nothing asked.
    let (_, again) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    assert_eq!(again.setup_creates, first.setup_creates);
    assert!(first.setup_creates.is_some());
    assert_eq!(
        again.review.count, first.review.count,
        "{:?}",
        again.review.items
    );
    assert_eq!(
        (
            again.insert_candidates,
            again.update_candidates,
            again.remembered.len()
        ),
        (
            first.insert_candidates,
            first.update_candidates,
            first.remembered.len()
        )
    );
    let shape = |plan: &console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary| {
        (plan.rows.iter())
            .map(|r| {
                (
                    r.source_key.clone(),
                    r.outcome,
                    r.employee_number.clone(),
                    r.new_person.is_some(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(shape(&again), shape(&first));
    // The 사업자등록번호 entered by hand can be entered again.
    entity(&i, HAND, "Hand Site").await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn starting_over_is_refused_after_go_live_mid_apply_and_beside_a_rollback(pool: PgPool) {
    let i = importer(pool).await;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    let hr = &i.f.hr;
    let jobs = "SELECT count(*) FROM setup_resets WHERE org_id = $1";
    for (job, code) in [
        ("apply_job = '{\"state\": \"applying\"}'", "import_applying"),
        (
            "rollback_job = '{\"state\": \"queued\"}'",
            "import_rollback_queued",
        ),
    ] {
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "UPDATE data_import_runs SET {job} WHERE org_id = $1 AND id = $2"
        )))
        .bind(i.org())
        .bind(run)
        .execute(&i.owner)
        .await
        .unwrap();
        let refused = hr
            .start_setup_reset(i.f.principal.clone())
            .await
            .unwrap_err();
        assert_eq!((refused.status.as_u16(), refused.code), (409, code));
        assert_eq!(count(&i, jobs).await, 0, "nothing written");
        sqlx::query(
            "UPDATE data_import_runs SET apply_job = NULL, rollback_job = NULL \
              WHERE org_id = $1 AND id = $2",
        )
        .bind(i.org())
        .bind(run)
        .execute(&i.owner)
        .await
        .unwrap();
    }
    i.operating().await;
    let refused = hr
        .start_setup_reset(i.f.principal.clone())
        .await
        .unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.code),
        (409, "phase_not_setup")
    );
    let read = hr.setup_reset_view(&i.f.principal).await.unwrap_err();
    assert_eq!(read.code, "phase_not_setup");
    assert_eq!(count(&i, jobs).await, 0, "nothing written");
    assert_eq!(count(&i, ENTITIES).await, 2, "nothing removed");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn while_a_start_over_runs_setup_writes_and_another_start_over_are_refused(pool: PgPool) {
    use console_hr_adapter_postgres::registration_void::SetupDeleteRequest;
    let i = importer(pool).await;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    // A job queued and not yet driven, as one is between its request and its driver.
    sqlx::query(
        "INSERT INTO setup_resets (org_id, state, counts, requested_by, principal) \
         VALUES ($1, 'queued', '{}', $2, '{}')",
    )
    .bind(i.org())
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();
    let hr = &i.f.hr;
    let again = hr
        .start_setup_reset(i.f.principal.clone())
        .await
        .unwrap_err();
    assert_eq!(
        (again.status.as_u16(), again.code),
        (409, "setup_resetting")
    );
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
    let delete = hr
        .setup_delete_employee(i.f.principal.clone(), person, body)
        .await
        .unwrap_err();
    assert_eq!(
        (delete.status.as_u16(), delete.code),
        (409, "setup_resetting")
    );
    // A structure write is refused the same way.
    let store = console_entity_adapter_postgres::PgEntityStore::new(i.f.rt.clone());
    let actor = crate::file_place::actor(&i);
    let made = store
        .create_entity(
            &crate::entity_fixture::cmd(&actor),
            crate::entity_fixture::corporation(HAND.0, HAND.1),
        )
        .await;
    assert!(
        made.as_ref()
            .is_err_and(|e| format!("{e:?}").contains("setup_resetting")),
        "{made:?}"
    );
    assert_eq!(count(&i, ENTITIES).await, 2, "nothing written");
}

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

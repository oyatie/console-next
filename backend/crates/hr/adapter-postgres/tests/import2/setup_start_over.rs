// SPDX-License-Identifier: LicenseRef-Proprietary
//! Start over during setup: one job takes the tenant back to an empty setup. The same roster then
//! plans exactly as it did the first time, its legal entities and workplaces included; a
//! business registration number entered by hand can be entered again; a linked sign-in account stays with its
//! grants, unlinked. Refused after go-live, while an import applies or a rollback waits, and while
//! a start over runs, when every setup write is refused too. People and companies are synthetic.

use console_hr_adapter_postgres::setup_reset::{SetupResetCounts, SetupResetJob};
use sqlx::PgPool;
use uuid::Uuid;

use crate::file_place::entity;
use crate::harness::Importer;
use crate::setup_org::{ENTITIES, PLACED, TEAMS, WORKPLACES, count, dry, roster};

const HAND: (&str, &str, &str) = ("Synthetic Hand Co.", "000211-0006259", "000-81-00071");

/// The requester needs live operator access, including on restart.
pub(crate) async fn importer(pool: PgPool) -> Importer {
    let i = crate::harness::importer(pool).await;
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE org_id = $1 AND id = $2")
        .bind(i.org())
        .bind(i.f.principal.user_id.as_uuid())
        .execute(&i.owner)
        .await
        .unwrap();
    i
}

/// Starts over with the counts the dialog reads now: a setup this small ends within the request,
/// which answers with how it ended.
pub(crate) async fn start_over(i: &Importer) -> SetupResetJob {
    let shown =
        i.f.hr
            .setup_reset_view(&i.f.principal)
            .await
            .unwrap()
            .counts;
    i.f.hr
        .start_setup_reset(i.f.principal.clone(), shown)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn starting_over_empties_setup_and_the_same_roster_plans_as_the_first_time(pool: PgPool) {
    let i = importer(pool).await;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    // A legal entity, its registration and workplace entered by hand.
    entity(&i, HAND, "Hand Site").await;
    // Two records resolved as one person: they go by their own path, before the import is undone.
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
    // Its end reaches every open page through the tenant-wide change hint.
    assert_eq!(
        count(
            &i,
            "SELECT count(*) FROM resource_changes c JOIN audit_events a ON a.id = c.audit_event_id \
            WHERE c.org_id = $1 AND c.resource_type = 'tenant' AND a.action = 'org.setup_reset'"
        )
        .await,
        1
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
    // The business registration number entered by hand can be entered again.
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
            .start_setup_reset(i.f.principal.clone(), SetupResetCounts::default())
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
        .start_setup_reset(i.f.principal.clone(), SetupResetCounts::default())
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
        .start_setup_reset(i.f.principal.clone(), SetupResetCounts::default())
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
    // The bulk setup delete is refused whole, before anyone is cancelled.
    let bulk: console_hr_adapter_postgres::registration_void::BulkSetupDeleteRequest =
        serde_json::from_value(serde_json::json!({ "employee_ids": [person] })).unwrap();
    let bulk = hr
        .bulk_setup_delete_employees(i.f.principal.clone(), bulk)
        .await
        .unwrap_err();
    assert_eq!((bulk.status.as_u16(), bulk.code), (409, "setup_resetting"));
    let voided: Option<time::OffsetDateTime> =
        sqlx::query_scalar("SELECT voided_at FROM employees WHERE id = $1")
            .bind(person)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    assert_eq!(voided, None, "nobody cancelled");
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

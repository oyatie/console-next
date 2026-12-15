// SPDX-License-Identifier: LicenseRef-Proprietary
//! What a setup removal must never take with the place: a person who has since moved elsewhere, a
//! person someone signs in as, or an employment to another legal entity (only a group transfer
//! moves that). The person is untouched each time. People and numbers are synthetic.

use console_entity_adapter_postgres::PgEntityStore;
use console_hr_adapter_postgres::lifecycle::requests::CreateEmployeeLifecycleEventRequest;
use console_hr_adapter_postgres::registration_void::SetupDeleteRequest;
use console_hr_adapter_postgres::setup_removal::{SetupRemovalPlace, SetupRemovalRequest};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::entity_fixture;
use crate::file_place::{ENTITY, actor, entity};
use crate::harness::{Importer, importer};
use crate::setup_removal::{removal, staffed};

/// A second workplace of the workplace's legal entity, under the same certificate.
pub(crate) async fn sibling(i: &Importer, workplace: Uuid, name: &str) -> Uuid {
    let (legal_entity, registration): (Uuid, Uuid) = sqlx::query_as(
        "SELECT legal_entity_id, registration_id FROM workplaces WHERE org_id = $1 AND id = $2",
    )
    .bind(i.org())
    .bind(workplace)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    let store = PgEntityStore::new(i.f.rt.clone());
    let cmd = entity_fixture::cmd(&actor(i));
    let input = entity_fixture::workplace_from(registration, name);
    let made = store.create_workplace(&cmd, legal_entity, input, entity_fixture::port());
    made.await.unwrap().record.id
}

/// The person in the workplace's team (Avery), and their status and current workplace.
pub(crate) async fn avery(i: &Importer, team: Uuid) -> Uuid {
    sqlx::query_scalar("SELECT id FROM employees WHERE org_id = $1 AND org_unit_id = $2")
        .bind(i.org())
        .bind(team)
        .fetch_one(&i.owner)
        .await
        .unwrap()
}

pub(crate) async fn standing(i: &Importer, person: Uuid) -> (String, Option<Uuid>) {
    sqlx::query_as(
        "SELECT e.employment_status, p.workplace_id FROM employees e \
           LEFT JOIN employment_current_placements p ON p.org_id = e.org_id AND p.employee_id = e.id \
          WHERE e.org_id = $1 AND e.id = $2",
    )
    .bind(i.org())
    .bind(person)
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

pub(crate) fn workplace(id: Uuid) -> SetupRemovalPlace {
    SetupRemovalPlace {
        workplace_id: Some(id),
        ..SetupRemovalPlace::default()
    }
}

pub(crate) fn cancel(at: SetupRemovalPlace, people: i64) -> SetupRemovalRequest {
    SetupRemovalRequest {
        cancel_registrations: true,
        ..removal(at, people)
    }
}

/// Hired at W, transferred to V: cancelling W's registrations would void someone working at V.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_transferred_away_is_not_cancelled_with_the_workplace(pool: PgPool) {
    let i = importer(pool).await;
    let (w, team) = staffed(&i).await;
    let v = sibling(&i, w, "Synthetic Annex").await;
    let person = avery(&i, team).await;
    let on = time::OffsetDateTime::now_utc().date() - time::Duration::days(3);
    let body: CreateEmployeeLifecycleEventRequest = serde_json::from_value(json!({
        "event_type": "TRANSFER", "effective_date": on.to_string(), "to_workplace_id": v, "comment": "synthetic",
    }))
    .unwrap();
    let key = Uuid::new_v4().to_string();
    let hr = &i.f.hr;
    hr.record_lifecycle_event(i.f.principal.clone(), person, key, body)
        .await
        .unwrap();
    let read = hr.setup_removal_people(&i.f.principal, workplace(w)).await;
    assert_eq!(read.unwrap().people, 3);
    let refused = hr
        .setup_remove_place(i.f.principal.clone(), cancel(workplace(w), 3))
        .await;
    assert_eq!(refused.unwrap_err().code, "removal_person_placed_elsewhere");
    assert_eq!(standing(&i, person).await, ("ACTIVE".to_owned(), Some(v)));
}

/// Group-transferred out of the legal entity: removing the entity cannot cancel them, and says how
/// to free them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_group_transferred_out_is_not_cancelled_with_the_entity(pool: PgPool) {
    let i = importer(pool).await;
    let (w, team) = staffed(&i).await;
    let person = avery(&i, team).await;
    let name = format!("{ENTITY} 2");
    let (other, _) = entity(&i, (&name, "000211-0006259", "000-81-00071"), "Second Site").await;
    let on = (time::OffsetDateTime::now_utc().date() - time::Duration::days(3)).to_string();
    let body: CreateEmployeeLifecycleEventRequest = serde_json::from_value(json!({
        "event_type": "GROUP_TRANSFER", "effective_date": on, "to_workplace_id": other,
        "comment": "synthetic", "group_transfer": {"continuity": "SETTLED",
            "group_service_start_date": "2024-03-04", "consent_date": on,
            "consent_evidence_ref": "synthetic-consent"},
    }))
    .unwrap();
    let key = Uuid::new_v4().to_string();
    let hr = &i.f.hr;
    hr.record_lifecycle_event(i.f.principal.clone(), person, key, body)
        .await
        .unwrap();
    let entity_of_w: Uuid =
        sqlx::query_scalar("SELECT legal_entity_id FROM workplaces WHERE id = $1")
            .bind(w)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let whole = SetupRemovalPlace {
        legal_entity_id: Some(entity_of_w),
        ..SetupRemovalPlace::default()
    };
    let refused = hr
        .setup_remove_place(i.f.principal.clone(), cancel(whole, 3))
        .await;
    assert_eq!(
        refused.unwrap_err().code,
        "entity_removal_person_transferred"
    );
    assert_eq!(
        standing(&i, person).await,
        ("ACTIVE".to_owned(), Some(other))
    );
}

/// A person someone signs in as keeps their record: neither one delete nor a removal voids it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_with_a_sign_in_account_is_not_cancelled(pool: PgPool) {
    let i = importer(pool).await;
    let (w, team) = staffed(&i).await;
    let person = avery(&i, team).await;
    sqlx::query(
        "INSERT INTO users (id, display_name, roles, org_id, employee_id) \
         VALUES (gen_random_uuid(), 'Synthetic Colleague', '{}', $1, $2)",
    )
    .bind(i.org())
    .bind(person)
    .execute(&i.owner)
    .await
    .unwrap();
    let hr = &i.f.hr;
    let refused = hr
        .setup_remove_place(i.f.principal.clone(), cancel(workplace(w), 3))
        .await;
    assert_eq!(refused.unwrap_err().code, "account_linked");
    let at: time::OffsetDateTime =
        sqlx::query_scalar("SELECT updated_at FROM employees WHERE id = $1")
            .bind(person)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let version = at
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let one: SetupDeleteRequest =
        serde_json::from_value(json!({ "expected_updated_at": version })).unwrap();
    let refused = hr
        .setup_delete_employee(i.f.principal.clone(), person, one)
        .await;
    assert_eq!(refused.unwrap_err().code, "account_linked");
    assert_eq!(standing(&i, person).await, ("ACTIVE".to_owned(), Some(w)));
}

/// An employment belongs to its legal entity: a removal moves people only within it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn people_never_move_to_another_legal_entity_with_a_removal(pool: PgPool) {
    let i = importer(pool).await;
    let (w, team) = staffed(&i).await;
    let person = avery(&i, team).await;
    let name = format!("{ENTITY} 2");
    let (other, _) = entity(&i, (&name, "000211-0006259", "000-81-00071"), "Second Site").await;
    let entity_of_w: Uuid =
        sqlx::query_scalar("SELECT legal_entity_id FROM workplaces WHERE id = $1")
            .bind(w)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let whole = SetupRemovalPlace {
        legal_entity_id: Some(entity_of_w),
        ..SetupRemovalPlace::default()
    };
    for at in [workplace(w), whole] {
        let moving = SetupRemovalRequest {
            move_to_workplace_id: Some(other),
            ..removal(at, 3)
        };
        let refused =
            i.f.hr
                .setup_remove_place(i.f.principal.clone(), moving)
                .await;
        assert_eq!(refused.unwrap_err().code, "removal_needs_group_transfer");
    }
    assert_eq!(standing(&i, person).await, ("ACTIVE".to_owned(), Some(w)));
}

/// A rollback waiting to run still needs the people it inserted where it put them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_removal_waits_for_a_queued_rollback(pool: PgPool) {
    let i = importer(pool).await;
    let (w, _) = staffed(&i).await;
    sqlx::query(
        "UPDATE data_import_runs SET rollback_job = '{\"state\": \"queued\"}' \
          WHERE org_id = $1 AND status = 'APPLIED'",
    )
    .bind(i.org())
    .execute(&i.owner)
    .await
    .unwrap();
    let refused =
        i.f.hr
            .setup_removal_people(&i.f.principal, workplace(w))
            .await;
    assert_eq!(refused.unwrap_err().code, "import_rollback_queued");
}

/// A removal and a rollback each take the tenant's recording lock before any unit or person, so
/// they never interleave: the rollback waits for the lock, and the removal is refused while it is
/// held. Once the rollback has run, the removal finds its people changed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_removal_and_a_rollback_run_one_after_the_other(pool: PgPool) {
    use console_hr_adapter_postgres::corrections::SecondPersonContext;
    use console_hr_adapter_postgres::import::rollback::RollbackRequest;
    let i = importer(pool).await;
    let (w, _) = staffed(&i).await;
    let run: Uuid = sqlx::query_scalar(
        "SELECT id FROM data_import_runs WHERE org_id = $1 AND status = 'APPLIED'",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    let preview = (i.f.hr.preview_import_rollback(i.f.principal.clone(), run))
        .await
        .unwrap();
    let body = RollbackRequest {
        preview_digest: preview.preview_digest,
        acknowledged: true,
        reason_code: None,
        note: None,
        step_up: None,
    };
    let solo = SecondPersonContext {
        other_eligible_holders: 0,
        sole_holder_refuse: false,
        routed: false,
    };
    let mut gate = i.owner.begin().await.unwrap();
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("employee_rrn:{}", i.org()))
        .execute(gate.as_mut())
        .await
        .unwrap();
    let hr = &i.f.hr;
    let rolling = hr.rollback_import(i.f.principal.clone(), run, body, None, solo);
    let release = async {
        for _ in 0..200 {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_locks WHERE locktype = 'advisory' AND NOT granted \
                   AND database = (SELECT oid FROM pg_database WHERE datname = current_database())",
            )
            .fetch_one(&i.owner)
            .await
            .unwrap();
            if waiting == 1 {
                let removing = cancel(workplace(w), 3);
                let refused = hr.setup_remove_place(i.f.principal.clone(), removing).await;
                assert_eq!(refused.unwrap_err().code, "import_applying");
                return gate.commit().await.unwrap();
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        panic!("the rollback did not wait for the recording lock");
    };
    let (rolled, ()) = tokio::join!(rolling, release);
    rolled.unwrap();
    let after = hr
        .setup_remove_place(i.f.principal.clone(), cancel(workplace(w), 3))
        .await;
    assert_eq!(after.unwrap_err().code, "removal_people_changed");
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! A legal entity's setup removal moves its people to a workplace of another legal entity: before
//! go-live that corrects where they were employed, so their open employments, placements and
//! company follow, read back through the as-of directory and the placement payroll reads. Someone
//! group-transferred out since no longer blocks the removal. People and numbers are synthetic.

use console_hr_adapter_postgres::directory::read_filters::EmployeeListQuery;
use console_hr_adapter_postgres::lifecycle::requests::CreateEmployeeLifecycleEventRequest;
use console_hr_adapter_postgres::setup_removal::{SetupRemovalPlace, SetupRemovalRequest};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::file_place::{ENTITY, entity};
use crate::harness::{Importer, importer};
use crate::setup_removal::{removal, staffed};
use crate::setup_removal_holds::avery;

/// Group-transfers `person` to workplace `to` of another legal entity, three days ago.
async fn transfer(i: &Importer, person: Uuid, to: Uuid) {
    let on = (time::OffsetDateTime::now_utc().date() - time::Duration::days(3)).to_string();
    let body: CreateEmployeeLifecycleEventRequest = serde_json::from_value(json!({
        "event_type": "GROUP_TRANSFER", "effective_date": on, "to_workplace_id": to,
        "comment": "synthetic", "group_transfer": {"continuity": "SETTLED",
            "group_service_start_date": "2024-03-04", "consent_date": on,
            "consent_evidence_ref": "synthetic-consent"},
    }))
    .unwrap();
    let key = Uuid::new_v4().to_string();
    (i.f.hr
        .record_lifecycle_event(i.f.principal.clone(), person, key, body))
    .await
    .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_legal_entity_whose_person_was_group_transferred_out_goes_by_moving_its_people(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let (w, team) = staffed(&i).await;
    let person = avery(&i, team).await;
    let name = format!("{ENTITY} 2");
    let (other, _) = entity(&i, (&name, "000211-0006259", "000-81-00071"), "Second Site").await;
    transfer(&i, person, other).await;
    let hr = &i.f.hr;
    let (from, to): (Uuid, Uuid) = sqlx::query_as(
        "SELECT (SELECT legal_entity_id FROM workplaces WHERE id = $1), \
                (SELECT legal_entity_id FROM workplaces WHERE id = $2)",
    )
    .bind(w)
    .bind(other)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    let whole = SetupRemovalPlace {
        legal_entity_id: Some(from),
        ..SetupRemovalPlace::default()
    };
    let moving = SetupRemovalRequest {
        move_to_workplace_id: Some(other),
        ..removal(whole, 3)
    };
    let done = hr
        .setup_remove_place(i.f.principal.clone(), moving)
        .await
        .unwrap();
    assert_eq!((done.moved, done.cancelled), (3, 0));
    // The as-of directory today: everyone at the receiving entity's workplace, under its name.
    let page = hr
        .list_employees(
            i.f.principal.clone(),
            EmployeeListQuery {
                as_of: Some(time::OffsetDateTime::now_utc().date().to_string()),
                ..EmployeeListQuery::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(page.items.len(), 3);
    for item in &page.items {
        let e = &item.employee;
        assert_eq!(
            (e.legal_entity_id, e.workplace_id),
            (Some(to), Some(other)),
            "{}",
            e.id
        );
        assert_eq!(e.company, name, "{}", e.id);
    }
    // The employment periods payroll and insurance read: every open employment is at the
    // receiving entity, and so is every live placement.
    let open: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT legal_entity_id FROM employment_heads \
          WHERE org_id = $1 AND valid_to IS NULL AND employee_id IS NOT NULL",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert_eq!(open, vec![to]);
    let placed: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT legal_entity_id FROM employment_assignments \
          WHERE org_id = $1 AND superseded_at IS NULL",
    )
    .bind(i.org())
    .fetch_all(&i.owner)
    .await
    .unwrap();
    assert_eq!(placed, vec![to]);
    let voided: bool =
        sqlx::query_scalar("SELECT voided_at IS NOT NULL FROM legal_entities WHERE id = $1")
            .bind(from)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    assert!(voided);
}

/// Removing the legal entity someone was group-transferred into moves their open employment back
/// with them; after go-live the guard refuses that re-point.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_open_employment_follows_its_people_in_setup_and_keeps_its_entity_after_go_live(
    pool: PgPool,
) {
    let i = importer(pool).await;
    let (w, team) = staffed(&i).await;
    let person = avery(&i, team).await;
    let name = format!("{ENTITY} 2");
    let (other, _) = entity(&i, (&name, "000211-0006259", "000-81-00071"), "Second Site").await;
    transfer(&i, person, other).await;
    let (home, away): (Uuid, Uuid) = sqlx::query_as(
        "SELECT (SELECT legal_entity_id FROM workplaces WHERE id = $1), \
                (SELECT legal_entity_id FROM workplaces WHERE id = $2)",
    )
    .bind(w)
    .bind(other)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    let open = || async {
        sqlx::query_scalar::<_, Uuid>(
            "SELECT legal_entity_id FROM employment_heads WHERE employee_id = $1 AND valid_to IS NULL",
        )
        .bind(person)
        .fetch_one(&i.owner)
        .await
        .unwrap()
    };
    assert_eq!(
        open().await,
        away,
        "the transfer opened an employment at the receiving entity"
    );
    let whole = SetupRemovalPlace {
        legal_entity_id: Some(away),
        ..SetupRemovalPlace::default()
    };
    let moving = SetupRemovalRequest {
        move_to_workplace_id: Some(w),
        ..removal(whole, 1)
    };
    let done =
        i.f.hr
            .setup_remove_place(i.f.principal.clone(), moving)
            .await
            .unwrap();
    assert_eq!(done.moved, 1);
    assert_eq!(open().await, home);
    let (company, placed): (String, Uuid) = sqlx::query_as(
        "SELECT e.company, a.legal_entity_id FROM employees e JOIN employment_assignments a \
           ON a.employee_id = e.id AND a.superseded_at IS NULL AND a.valid_to IS NULL WHERE e.id = $1",
    )
    .bind(person)
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!((company.as_str(), placed), (ENTITY, home));
    i.operating().await;
    let refused = sqlx::query(
        "UPDATE employment_heads SET legal_entity_id = $2 WHERE employee_id = $1 AND valid_to IS NULL",
    )
    .bind(person)
    .bind(away)
    .execute(&i.owner)
    .await
    .unwrap_err();
    assert!(
        refused.to_string().contains("employment_head_immutable"),
        "{refused}"
    );
}

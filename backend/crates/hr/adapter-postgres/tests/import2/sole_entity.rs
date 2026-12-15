// SPDX-License-Identifier: LicenseRef-Proprietary
//! A tenant with one legal entity: a file with no legal entity or workplace column places
//! everyone with no question, at the one workplace, or at the primary one unless a
//! department sits elsewhere. Former employees take the same legal entity. People and
//! numbers are synthetic.

use console_entity_application::CloseLegalEntity;
use console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;
use uuid::Uuid;

use crate::entity_fixture;
use crate::file_place::{ENTITY, actor, department, entity};
use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{Importer, importer, table};

/// Three people, the last a former employee; the second in Sales; the run and its plan.
async fn plan(i: &Importer) -> (Uuid, EmployeeImportDryRunSummary) {
    let header = [
        "name",
        "rrn",
        "employee_number",
        "hire_date",
        "org_unit",
        "employment_status",
        "exit_date",
    ];
    let people = [
        ("", "ACTIVE", ""),
        ("Sales", "ACTIVE", ""),
        ("Old Team", "EXITED", "2025-01-31"),
    ];
    let mut rows = vec![header.map(str::to_owned).to_vec()];
    for (n, (unit, status, exit)) in people.iter().enumerate() {
        let number = format!("S-{}", n + 1);
        let rrn = synthetic_rrn(&number);
        let name = format!("Synthetic Person {}", n + 1);
        let cells = [
            name,
            rrn,
            number,
            "2024-03-04".into(),
            (*unit).into(),
            (*status).into(),
            (*exit).into(),
        ];
        rows.push(cells.to_vec());
    }
    let cells: Vec<Vec<&str>> = (rows.iter())
        .map(|r| r.iter().map(String::as_str).collect())
        .collect();
    let sheet: Vec<&[&str]> = cells.iter().map(Vec::as_slice).collect();
    let sheets = vec![table("People", 0, &sheet)];
    let run = (i
        .preview(
            "one-entity.xlsx",
            &sheets,
            &WorkbookMappingRequest::default(),
        )
        .await)
        .unwrap()
        .run_id;
    (run, i.dry_run(run, Decisions::default()).await)
}

/// The file of [`plan`], placed with no question: each row's (department, workplace).
async fn import(i: &Importer) -> (Uuid, Vec<(Option<Uuid>, Option<Uuid>)>, String) {
    let (run, plan) = self::plan(i).await;
    assert_eq!(plan.review.items.len(), 0, "{:?}", plan.review.items);
    let placed = (plan.rows.iter())
        .map(|r| {
            r.new_person
                .as_ref()
                .map_or((None, None), |p| (p.org_unit_id, p.workplace_id))
        })
        .collect();
    (run, placed, plan.dry_run_digest)
}

async fn applied_under_the_entity(i: &Importer, run: Uuid, digest: &str) {
    i.apply(run, digest).await.unwrap();
    let sql = format!("SELECT count(*) FROM employees WHERE org_id = $1 AND company = '{ENTITY}'");
    assert_eq!(i.count(&sql).await, 3);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_legal_entity_with_one_workplace_places_everyone_unasked(pool: PgPool) {
    let i = importer(pool).await;
    let (head, store) = entity(
        &i,
        (ENTITY, "000211-0006241", "000-81-00009"),
        "Head Office",
    )
    .await;
    let sales = department(&i, &store, "Sales", head).await;
    let (run, placed, digest) = import(&i).await;
    assert_eq!(
        placed,
        [
            (None, Some(head)),
            (Some(sales), Some(head)),
            (None, Some(head))
        ]
    );
    applied_under_the_entity(&i, run, &digest).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_legal_entity_with_two_workplaces_uses_its_primary(pool: PgPool) {
    let i = importer(pool).await;
    let store = console_entity_adapter_postgres::PgEntityStore::new(i.f.rt.clone());
    let (entity, sites) = entity_fixture::two_workplaces(&store, &actor(&i)).await;
    let primary: Uuid =
        sqlx::query_scalar("SELECT primary_workplace_id FROM legal_entities WHERE id = $1")
            .bind(entity)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    let other = sites.iter().map(|s| s.0).find(|s| *s != primary).unwrap();
    let sales = department(&i, &store, "Sales", other).await;
    let (run, placed, digest) = import(&i).await;
    assert_eq!(
        placed,
        [
            (None, Some(primary)),
            (Some(sales), Some(other)),
            (None, Some(primary))
        ]
    );
    applied_under_the_entity(&i, run, &digest).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_closed_legal_entity_beside_one_open_one_leaves_the_rows_unfilled(pool: PgPool) {
    // regression: with one legal entity closed and one open, a row naming none was filled with
    // the open one, so a former employee of the closed one would be written to the other.
    let i = importer(pool).await;
    let (old_site, store) =
        entity(&i, (ENTITY, "000211-0006241", "000-81-00009"), "Old Site").await;
    let old: Uuid = sqlx::query_scalar("SELECT legal_entity_id FROM workplaces WHERE id = $1")
        .bind(old_site)
        .fetch_one(&i.owner)
        .await
        .unwrap();
    let today: String = sqlx::query_scalar("SELECT entity_today()::text")
        .fetch_one(&i.owner)
        .await
        .unwrap();
    let close = CloseLegalEntity {
        closed_on: Some(today),
        reason_code: Some("BUSINESS_CLOSED".into()),
    };
    let port = entity_fixture::port();
    (store
        .close_entity(&entity_fixture::cmd(&actor(&i)), old, close, port)
        .await)
        .unwrap();
    let open = (&*format!("{ENTITY} 2"), "000211-0006259", "000-81-00071");
    let (open_site, _) = entity(&i, open, "Head Office").await;
    let (_, plan) = plan(&i).await;
    let filled: Vec<_> = (plan.rows.iter())
        .filter(|r| r.new_person.as_ref().and_then(|p| p.workplace_id) == Some(open_site))
        .collect();
    assert!(filled.is_empty(), "{filled:?}");
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two legal entities that each have a Sales Division > Sales 1: two distinct teams. A
//! roster's department path places each person in their own entity's team, asks once
//! about a path given with no entity, offers the last department of a path that leads
//! elsewhere, and carries a path that leads nowhere. Re-importing the same file changes
//! nobody's department. People and numbers are synthetic.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Decisions;
use sqlx::PgPool;
use uuid::Uuid;

use crate::entity_fixture;
use crate::file_place::{ENTITY, actor, entity};
use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{Importer, importer, table};

const PATH: &str = "Sales Division > Sales 1";

/// Each entity's head office and the Sales 1 team under its Sales Division.
pub(crate) async fn two_entities(i: &Importer) -> Vec<(String, Uuid, Uuid)> {
    let registered = [
        (ENTITY.to_owned(), "000211-0006241", "000-81-00009"),
        (format!("{ENTITY} 2"), "000211-0006259", "000-81-00071"),
    ];
    let mut out = Vec::new();
    for (name, crn, brn) in registered {
        let (head, store) = entity(i, (&name, crn, brn), "Head Office").await;
        let actor = entity_fixture::cmd(&actor(i));
        let ops = vec![
            entity_fixture::under_workplace("division", "Sales Division", head),
            entity_fixture::under_ref("team", "Sales 1", "division"),
        ];
        let made = store
            .apply_org_setup_batch(&actor, ops, entity_fixture::port())
            .await;
        out.push((name, head, made.unwrap().units[1].org_unit_id));
    }
    out
}

fn roster(entities: &[(String, Uuid, Uuid)]) -> Vec<Vec<String>> {
    let (a, b) = (entities[0].0.as_str(), entities[1].0.as_str());
    let people = [
        (a, PATH),
        (b, PATH),
        ("", PATH),
        ("", PATH),
        (a, "Marketing > Sales 1"),
        (a, "New Division > New Team"),
    ];
    let mut rows = vec![
        [
            "name",
            "rrn",
            "employee_number",
            "hire_date",
            "company",
            "org_unit",
        ]
        .map(str::to_owned)
        .to_vec(),
    ];
    for (n, (company, unit)) in people.iter().enumerate() {
        let number = format!("P-{}", n + 1);
        let name = format!("Synthetic Person {}", n + 1);
        let rrn = synthetic_rrn(&number);
        rows.push(
            [
                name,
                rrn,
                number,
                "2024-03-04".into(),
                (*company).into(),
                (*unit).into(),
            ]
            .to_vec(),
        );
    }
    rows
}

async fn upload(i: &Importer, rows: &[Vec<String>]) -> Uuid {
    let cells: Vec<Vec<&str>> = (rows.iter())
        .map(|r| r.iter().map(String::as_str).collect())
        .collect();
    let sheet: Vec<&[&str]> = cells.iter().map(Vec::as_slice).collect();
    let sheets = vec![table("People", 0, &sheet)];
    i.preview("paths.xlsx", &sheets, &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_path_places_people_within_their_own_legal_entity(pool: PgPool) {
    let i = importer(pool).await;
    let entities = two_entities(&i).await;
    // After go-live: during setup the paths the console lacks are created, not offered.
    i.operating().await;
    let rows = roster(&entities);
    let run = upload(&i, &rows).await;
    let asked = i.dry_run(run, Decisions::default()).await;
    let mut decisions = Decisions::default();
    for item in (asked.review.items.iter()).filter(|x| x.reason == "company_unconfirmed") {
        let pick = (item.candidates.iter()).find(|c| Some(&c.name) == item.value.as_ref());
        let pick = pick.unwrap_or_else(|| unreachable!("{item:?}"));
        decisions
            .company_map
            .insert(item.resolution.as_ref().unwrap().key.clone(), Some(pick.id));
    }
    assert_eq!(decisions.company_map.len(), 2, "{:?}", asked.review.items);
    let plan = i.dry_run(run, decisions.clone()).await;
    let placed: Vec<_> = (plan.rows.iter())
        .map(|r| {
            r.new_person
                .as_ref()
                .map(|p| (p.org_unit_id, p.org_unit_path.clone()))
        })
        .collect();
    let path = |p: &str| p.split(" > ").map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(
        placed,
        [
            Some((Some(entities[0].2), path(PATH))),
            Some((Some(entities[1].2), path(PATH))),
            Some((None, path(PATH))),
            Some((None, path(PATH))),
            Some((None, path("Marketing > Sales 1"))),
            Some((None, path("New Division > New Team"))),
        ]
    );
    let units: Vec<_> = (plan.review.items.iter())
        .filter(|x| x.field == Some("org_unit"))
        .map(|x| {
            (
                x.value.as_deref(),
                x.rows,
                x.candidates.iter().map(|c| c.basis).collect::<Vec<_>>(),
            )
        })
        .collect();
    let asked: Vec<_> = units
        .iter()
        .filter(|u| u.0 == Some(PATH))
        .map(|u| u.1)
        .collect();
    assert_eq!(asked, [2], "asked once for both rows: {units:?}");
    let elsewhere = units
        .iter()
        .find(|u| u.0 == Some("Marketing > Sales 1"))
        .unwrap();
    assert!(elsewhere.2.contains(&"path"), "{units:?}");
    i.apply(run, &plan.dry_run_digest).await.unwrap();

    let again = upload(&i, &rows).await;
    let replan = i.dry_run(again, decisions).await;
    for n in [0, 1] {
        let row = &replan.rows[n];
        assert!(row.new_person.is_none(), "row {n} is on file");
        assert!(
            row.deferred.iter().all(|d| d.field != "org_unit"),
            "row {n}: {:?}",
            row.deferred
        );
    }
}

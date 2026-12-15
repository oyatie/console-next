// SPDX-License-Identifier: LicenseRef-Proprietary
//! The people an applied run leaves without a department, counted alike by the apply, the
//! migration check's placement lines and the unplaced list.

use console_hr_adapter_postgres::import::unplaced::UnplacedQuery;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use serde_json::json;
use sqlx::PgPool;

use crate::harness::{decisions, importer, table};
/// The placement lines count, at each workplace, the people whose department text
/// bound no department; with the line of people at no workplace they add up to the
/// unplaced list, and to the count the apply names.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_placement_line_counts_its_people_whose_department_bound_none(pool: PgPool) {
    let i = importer(pool).await;
    let registered = (crate::file_place::ENTITY, "000211-0006241", "000-81-00009");
    let (head, _) = crate::file_place::entity(&i, registered, "Head Office").await;
    // After go-live: during setup an unknown department is created, so nobody is unplaced.
    i.operating().await;
    let header: &[&str] = &[
        "name",
        "rrn",
        "hire_date",
        "company",
        "workplace",
        "org_unit",
    ];
    let sheets = vec![table(
        "People",
        0,
        &[
            header,
            &[
                "Avery Stone",
                "900101-1234567",
                "2024-03-04",
                crate::file_place::ENTITY,
                "Head Office",
                "Unknown Team",
            ],
            &[
                "Blair Moss",
                "850505-2345671",
                "2023-01-02",
                crate::file_place::ENTITY,
                "Head Office",
                "",
            ],
        ],
    )];
    let run = i
        .preview("people.xlsx", &sheets, &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    let first = i.dry_run(run, decisions()).await;
    let mut confirmed = decisions();
    for item in (first.review.items.iter()).filter(|x| x.reason == "company_unconfirmed") {
        let key = item.resolution.as_ref().unwrap().key.clone();
        confirmed
            .company_map
            .insert(key, Some(item.candidates[0].id));
    }
    let plan = i.dry_run(run, confirmed).await;
    let placed: Vec<_> = (plan.rows.iter())
        .map(|r| r.new_person.as_ref().unwrap().workplace_id)
        .collect();
    assert_eq!(placed, [Some(head), Some(head)]);
    // The dry run offers to create Unknown Team, so it counts nobody unplaced; applied
    // without creating it, Avery Stone comes in unplaced, and every count says so.
    let offered = plan
        .review
        .items
        .iter()
        .any(|x| x.reason == "unit_to_create");
    assert_eq!((offered, plan.unplaced.rows), (true, 0));
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    let applied = report.unplaced.unwrap();
    assert_eq!(
        (applied.rows, applied.by_reason.get("unit_unknown")),
        (1, Some(&1))
    );
    let rec =
        i.f.hr
            .import_reconcile(i.f.principal.clone(), run)
            .await
            .unwrap();
    assert_eq!(
        serde_json::to_value(&rec).unwrap()["placement"],
        json!([{"workplace_id": head, "from_file": 2, "outside_file": 0, "now": 2, "department_unplaced": 1}])
    );
    let query = UnplacedQuery {
        run_id: Some(run),
        after: None,
        limit: Some(50),
    };
    let list =
        i.f.hr
            .import_unplaced(i.f.principal.clone(), query)
            .await
            .unwrap();
    assert_eq!(list.count, 1);
}

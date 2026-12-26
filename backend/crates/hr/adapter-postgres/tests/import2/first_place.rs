// SPDX-License-Identifier: LicenseRef-Proprietary
//! People recorded with no legal entity and no workplace, and a later sheet that fills both in:
//! they are placed from their hire date, before and after go-live, and the rollback takes the
//! place back. Names and companies are synthetic.

use console_hr_adapter_postgres::corrections::SecondPersonContext;
use console_hr_adapter_postgres::import::rollback::{
    RollbackCredentials, RollbackRequest, rollback_binding,
};
use console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary;
use console_hr_adapter_postgres::import::unplaced::UnplacedQuery;
use console_hr_adapter_postgres::lifecycle::requests::BulkEmployeeLifecycleEventRequest;
use console_hr_domain::import::names::answer_key;
use console_hr_domain::import::plan::{Decisions, ImportRow, PlannedRow};
use console_platform_test_support::soft_passkey::passkey_service;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, importer};
use crate::setup_org::{ENTITIES, FIRST, PLACED, SITE, TEAMS, WORKPLACES, dry, roll_back, roster};

/// The roster with only who the people are.
fn bare(rows: &[Vec<String>]) -> Vec<Vec<String>> {
    let blank = |row: &Vec<String>| [&row[..4], &vec![String::new(); 3][..]].concat();
    [vec![rows[0].clone()], rows[1..].iter().map(blank).collect()].concat()
}

/// Each person's legal entity text, department, workplace and the day they are placed from.
async fn places(i: &Importer) -> Value {
    sqlx::query_scalar(
        "SELECT jsonb_agg(jsonb_build_array(e.company, e.org_unit, e.org_unit_id IS NOT NULL, \
           (SELECT r.name FROM workplace_revisions r WHERE r.workplace_id = a.workplace_id \
            ORDER BY r.version DESC LIMIT 1), a.valid_from) ORDER BY e.employee_number) \
         FROM employees e LEFT JOIN employment_assignments a \
           ON a.org_id = e.org_id AND a.employee_id = e.id AND a.superseded_at IS NULL \
         WHERE e.org_id = $1",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

async fn unplaced(i: &Importer) -> i64 {
    let query = UnplacedQuery::default();
    let page = (i.f.hr.import_unplaced(i.f.principal.clone(), query)).await;
    page.unwrap().count
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_later_sheet_builds_the_organisation_and_places_its_people(pool: PgPool) {
    let i = importer(pool).await;
    let whole = roster(1);
    let (run, plan) = dry(&i, "people.xlsx", &bare(&whole)).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let nowhere = places(&i).await;
    assert_eq!((i.count(PLACED).await, unplaced(&i).await), (0, 4));

    let (run, plan) = dry(&i, "places.xlsx", &whole).await;
    let shown: Vec<_> = (plan.rows.iter())
        .map(|r| (r.outcome, r.diff.len(), r.deferred.len()))
        .collect();
    assert_eq!(
        shown,
        [
            ("update", 3, 0),
            ("update", 3, 0),
            ("update", 3, 0),
            ("update", 2, 0),
        ]
    );
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(
        places(&i).await,
        json!([
            [
                "Synthetic One Co.",
                "Sales 1",
                true,
                "Head office",
                "2023-01-01"
            ],
            [
                "Synthetic One Co.",
                "Sales 1",
                true,
                "Head office",
                "2023-02-01"
            ],
            [
                "Synthetic Two Co.",
                "Sales 1",
                true,
                "Head office",
                "2023-03-01"
            ],
            [
                "Synthetic Two Co.",
                null,
                false,
                "Head office",
                "2023-04-01"
            ],
        ])
    );
    assert_eq!(unplaced(&i).await, 0);
    let (_, again) = dry(&i, "again.xlsx", &whole).await;
    assert!(again.rows.iter().all(|r| r.outcome == "unchanged"));

    let preview = (i.f.hr.preview_import_rollback(i.f.principal.clone(), run)).await;
    let shown: Vec<_> = (preview.unwrap().rows[0].fields.iter())
        .map(|f| (f.field.clone(), f.before.clone()))
        .collect();
    assert!(shown.contains(&("workplace".into(), None)), "{shown:?}");
    roll_back(&i, run).await;
    assert_eq!(places(&i).await, nowhere, "as before the second sheet");
    for left in [PLACED, ENTITIES, WORKPLACES, TEAMS] {
        assert_eq!(i.count(left).await, 0, "{left}");
    }
}

/// Texts that are no place here wait on the unplaced list. The same sheet once more changes
/// nothing about them, so it names nothing, nor once somebody was placed by hand meanwhile: they
/// stay where they were put.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_same_sheet_is_silent_about_texts_that_wait_for_a_place(pool: PgPool) {
    let i = importer(pool).await;
    let registered = (FIRST, "000211-0006241", "000-81-00009");
    let (site, store) = crate::file_place::entity(&i, registered, SITE).await;
    let mut sheet = bare(&roster(1));
    for row in &mut sheet[1..] {
        row.splice(5.., ["Client site".into(), "Night shift".into()]);
    }
    let row = ImportRow {
        workplace: Some("Client site".into()),
        ..ImportRow::default()
    };
    let mut nowhere = Decisions::default();
    (nowhere.workplace_map).insert("Client site".into(), None);
    (nowhere.unit_map).insert(answer_key(&row, "Night shift", true), None);
    let (run, _) = dry(&i, "people.xlsx", &sheet).await;
    let plan = i.dry_run(run, nowhere).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!((i.count(PLACED).await, unplaced(&i).await), (0, 4));

    let said = |plan: &EmployeeImportDryRunSummary| -> Vec<_> {
        let held = |r: &PlannedRow| r.deferred.iter().map(|d| d.field).collect::<Vec<_>>();
        plan.rows.iter().map(|r| (r.outcome, held(r))).collect()
    };
    let (_, again) = dry(&i, "again.xlsx", &sheet).await;
    assert_eq!(said(&again), vec![("unchanged", vec![]); 4]);
    assert_eq!(again.review.count, 0, "{:?}", again.review.items);

    let me = *i.f.principal.user_id.as_uuid();
    crate::lifecycle_grant::grant(&i.owner, i.org(), me).await;
    let hand: BulkEmployeeLifecycleEventRequest = serde_json::from_value(json!({
        "event_type": "TRANSFER", "employee_ids": [i.person(&sheet[1][0]).await.0],
        "to_org_unit_id": crate::file_place::department(&i, &store, "Desk", site).await,
        "effective_date": "2026-01-01", "comment": "synthetic",
    }))
    .unwrap();
    let key = Uuid::new_v4().to_string();
    (i.f.hr
        .bulk_lifecycle_events(i.f.principal.clone(), key, hand))
    .await
    .unwrap();
    let put = places(&i).await;
    assert_eq!((put[0][1].clone(), unplaced(&i).await), (json!("Desk"), 3));
    // Somebody new gives the sheet something to write.
    let mut newcomer = bare(&roster(5)).remove(1);
    newcomer.splice(5.., sheet[1][5..].iter().cloned());
    sheet.push(newcomer);
    let (run, plan) = dry(&i, "later.xlsx", &sheet).await;
    assert_eq!(said(&plan)[..4], vec![("unchanged", vec![]); 4]);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!((&places(&i).await[0], unplaced(&i).await), (&put[0], 4));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn once_live_a_later_sheet_places_people_and_a_move_since_holds_the_rollback(pool: PgPool) {
    let i = importer(pool.clone()).await;
    let one = &roster(1)[..2];
    let (run, plan) = dry(&i, "people.xlsx", &bare(one)).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    let registered = (crate::file_place::ENTITY, "000211-0006241", "000-81-00009");
    crate::file_place::entity(&i, registered, "Head office").await;
    i.operating().await;

    // No legal entity in the file: the workplace names it. The unknown team waits on the
    // unplaced list, which shows the person until someone gives them one.
    let mut filled = one.to_vec();
    filled[1][4] = String::new();
    let (run, plan) = dry(&i, "places.xlsx", &filled).await;
    let row = &plan.rows[0];
    let held: Vec<_> = row.deferred.iter().map(|d| (d.field, d.route)).collect();
    assert_eq!(
        (row.outcome, held),
        ("update", vec![("org_unit", "placement")])
    );
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(
        places(&i).await,
        json!([[
            crate::file_place::ENTITY,
            null,
            false,
            "Head office",
            "2023-01-01"
        ]])
    );
    assert_eq!(unplaced(&i).await, 1);

    let user = || i.f.principal.clone();
    let preview = i.f.hr.preview_import_rollback(user(), run).await.unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    sqlx::query("UPDATE employment_assignments SET valid_to = '2024-01-01' WHERE org_id = $1")
        .bind(i.org())
        .execute(&i.owner)
        .await
        .unwrap();
    let moved = i.f.hr.preview_import_rollback(user(), run).await.unwrap();
    let held: Vec<_> = moved.blockers.iter().map(|b| b.field.as_deref()).collect();
    assert_eq!(held, [Some("workplace")]);
    // No product path reopens a placement: put it back past the ledger's own guard.
    let mut tx = i.owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE employment_assignments SET valid_to = NULL WHERE org_id = $1")
        .bind(i.org())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    // Once live the run's only operator undoes it with a reason and their passkey.
    let digest = i.f.hr.preview_import_rollback(user(), run).await.unwrap();
    let digest = digest.preview_digest;
    let mut key = crate::rrn_governed::key(&pool, &i).await;
    let binding = rollback_binding(run, &digest);
    let request = RollbackRequest {
        preview_digest: digest,
        acknowledged: true,
        reason_code: Some("WRONG_FILE".into()),
        note: None,
        step_up: Some(crate::rrn_governed::proof(&pool, &i, &mut key, binding).await),
    };
    let credentials = RollbackCredentials {
        passkeys: Some(passkey_service()),
        idempotency_key: Uuid::new_v4().to_string(),
    };
    let solo = SecondPersonContext {
        other_eligible_holders: 0,
        sole_holder_refuse: false,
        routed: false,
    };
    (i.f.hr
        .rollback_import(user(), run, request, Some(credentials), solo)
        .await)
        .unwrap();
    let list = (i.f.hr.import_unplaced(user(), UnplacedQuery::default())).await;
    let list = serde_json::to_value(list.unwrap()).unwrap();
    assert_eq!(
        (&list["count"], &list["items"][0]["source_org_unit"]),
        (&json!(1), &json!(null)),
        "unplaced as before, without the department the rolled back file named"
    );
}

/// Placing oneself is an act on one's own record: someone else does it, as on the unplaced list.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_uploaders_own_place_is_held_for_someone_else(pool: PgPool) {
    let i = importer(pool).await;
    let one = &roster(1)[..2];
    let (run, plan) = dry(&i, "people.xlsx", &bare(one)).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    sqlx::query(
        "UPDATE users SET employee_id = (SELECT id FROM employees WHERE org_id = $1) WHERE id = $2",
    )
    .bind(i.org())
    .bind(*i.f.principal.user_id.as_uuid())
    .execute(&i.owner)
    .await
    .unwrap();
    let nowhere = places(&i).await;
    let (run, plan) = dry(&i, "places.xlsx", one).await;
    let row = &plan.rows[0];
    let held: Vec<_> = row.deferred.iter().map(|d| (d.field, d.route)).collect();
    let own = ["company", "workplace", "org_unit"].map(|field| (field, "own_record"));
    assert_eq!((row.outcome, held), ("unchanged", own.to_vec()));
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(places(&i).await, nowhere);
}

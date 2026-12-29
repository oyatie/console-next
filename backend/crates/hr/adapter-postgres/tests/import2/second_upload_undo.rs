// SPDX-License-Identifier: LicenseRef-Proprietary
//! Undoing what a later file wrote on people on file, and the contract end it does not write:
//! a first profile with what else the row gave, a probation confirmed since, and a contract that
//! would end before it starts. Names and values are made up.

use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_hr_domain::import::plan::Exclusion;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, decisions};
use crate::phone_untyped::phone;
use crate::second_upload::{FIRST, SECOND, roster};
use crate::second_upload_changes::{Cells, ends, loaded, trial};
use crate::untyped_profile::undo;

async fn applied(i: &Importer, person: Cells<'_>, changed: Cells<'_>) -> Uuid {
    let (run, plan) = trial(i, person, changed).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    run
}

const PROFILES: &str = "SELECT count(*) FROM employee_employment_profiles WHERE org_id = $1";

/// The second person has no profile. Whatever makes one - a type, or an end date alone, as in the
/// file that first brought them in - goes back with everything else the row wrote.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn once_live_a_first_profile_goes_back_with_what_else_the_row_gave(pool: PgPool) {
    let i = loaded(pool).await;
    i.operating().await;
    let (two, _, _) = i.person("Synthetic Two").await;
    let end = ("contract_end_date", "2027-01-01");
    for changed in [
        &[("employment_type", "Regular"), ("phone", "010-1111-2222")][..],
        &[("employment_type", "Contract"), end],
        &[end, ("probation_end_date", "2023-04-02")],
    ] {
        let run = applied(&i, SECOND, changed).await;
        assert_eq!(i.count(PROFILES).await, 2, "{changed:?}");
        if changed.contains(&end) {
            assert_eq!(ends(&i, two).await.0.as_deref(), Some("2027-01-01"));
        }
        undo(&i, run).await;
        assert_eq!(i.count(PROFILES).await, 1, "{changed:?}");
        assert_eq!(phone(&i, two).await, None, "{changed:?}");
    }
}

const DATED: Cells<'static> = &[
    ("contract_end_date", "2027-01-01"),
    ("probation_end_date", "2023-04-02"),
];
const REDATED: Cells<'static> = &[
    ("contract_end_date", "2028-01-01"),
    ("probation_end_date", "2023-05-02"),
];

/// The second person has no employment type. Before go-live a file's dates are written over none
/// and over others, the trial run shows both, and each undo puts back what was there.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn dates_without_an_employment_type_are_written_and_put_back(pool: PgPool) {
    let i = loaded(pool).await;
    let (two, _, _) = i.person("Synthetic Two").await;
    let mut runs = Vec::new();
    for (changed, was) in [
        (DATED, [None, None]),
        (REDATED, [Some(DATED[0].1), Some(DATED[1].1)]),
    ] {
        let (run, plan) = trial(&i, SECOND, changed).await;
        let row = &plan.rows[0];
        let shown: Vec<_> = (row.facts.iter())
            .map(|f| (f.field.as_str(), f.from.as_deref(), f.to.as_str()))
            .collect();
        let want = [0, 1].map(|n| (changed[n].0, was[n], changed[n].1));
        assert_eq!((shown, row.deferred.len()), (want.to_vec(), 0));
        i.apply(run, &plan.dry_run_digest).await.unwrap();
        runs.push(run);
    }
    let recorded = |dates: Cells<'_>| [0, 1].map(|n| Some(dates[n].1.to_owned())).into();
    assert_eq!(ends(&i, two).await, recorded(REDATED));
    undo(&i, runs[1]).await;
    assert_eq!(ends(&i, two).await, recorded(DATED));
    undo(&i, runs[0]).await;
    assert_eq!(i.count(PROFILES).await, 1, "only the first person's");
}

/// Once live another date waits for a renewal or a correction: the trial run and the receipt name
/// it with both values, and the record stays.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn once_live_other_dates_without_an_employment_type_wait_and_are_named(pool: PgPool) {
    let i = loaded(pool).await;
    let (two, _, _) = i.person("Synthetic Two").await;
    applied(&i, SECOND, DATED).await;
    let before = ends(&i, two).await;
    i.operating().await;
    let (run, plan) = trial(&i, SECOND, REDATED).await;
    assert!(plan.rows[0].facts.is_empty());
    let held = serde_json::to_value(&plan.rows[0].deferred).unwrap();
    let route = ["lifecycle", "correction"];
    let named = [0, 1].map(
        |n| json!({"field": DATED[n].0, "from": DATED[n].1, "to": REDATED[n].1, "route": route[n]}),
    );
    assert_eq!(held, json!(named));
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    let said: Vec<_> = (report.held_rows.iter().flat_map(|row| &row.deferred))
        .map(|h| (h.field.as_str(), h.route.as_str()))
        .collect();
    assert_eq!(said, [(DATED[0].0, route[0]), (DATED[1].0, route[1])]);
    assert_eq!(ends(&i, two).await, before);
}

/// Someone confirmed the end of the probation after the file dated it. Once live that holds the
/// undo; before go-live the confirmation goes back with the date it confirmed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_probation_confirmed_since_holds_the_undo_once_live(pool: PgPool) {
    let i = loaded(pool).await;
    let (one, _, _) = i.person("Synthetic One").await;
    let confirm = "UPDATE employee_employment_profiles SET probation_confirmed_at = now(), \
                   probation_confirmed_by = $2 WHERE employee_id = $1";
    let confirm = async || {
        let by = *i.f.principal.user_id.as_uuid();
        let done = sqlx::query(confirm).bind(one).bind(by).execute(&i.owner);
        done.await.unwrap();
    };
    let confirmed = "SELECT count(*) FROM employee_employment_profiles \
                     WHERE org_id = $1 AND probation_confirmed_at IS NOT NULL";
    let run = applied(&i, FIRST, &[("probation_end_date", "2024-09-03")]).await;
    confirm().await;
    undo(&i, run).await;
    assert_eq!(ends(&i, one).await.1.as_deref(), Some("2024-06-03"));
    assert_eq!(i.count(confirmed).await, 0);

    let emptied = "UPDATE employee_employment_profiles SET probation_end_date = NULL \
                   WHERE employee_id = $1";
    (sqlx::query(emptied).bind(one).execute(&i.owner).await).unwrap();
    i.operating().await;
    let run = applied(&i, FIRST, &[("probation_end_date", "2024-09-03")]).await;
    let held = async || {
        let preview = i.f.hr.preview_import_rollback(i.f.principal.clone(), run);
        let blockers = preview.await.unwrap().blockers;
        (blockers.into_iter())
            .filter_map(|b| b.field)
            .collect::<Vec<_>>()
    };
    assert!(held().await.is_empty());
    confirm().await;
    assert_eq!(held().await, ["probation_end_date"]);
}

/// A file with one row whose contract would end before the recorded start: that row waits with
/// its reason, the other person's goes in. Once live somebody leaves the row out first.
async fn one_row_waits(i: &Importer, live: bool) {
    let (one, _, _) = i.person("Synthetic One").await;
    let was = ends(i, one).await;
    let first = [&FIRST[..3], &[("contract_end_date", "2025-06-01")]].concat();
    let second = [&SECOND[..3], &[("phone", "010-1111-2222")]].concat();
    let sheet = roster(&[&first, &second]);
    let mapping = WorkbookMappingRequest::default();
    let run = (i.preview("two.xlsx", &[sheet], &mapping).await.unwrap()).run_id;
    let mut plan = i.dry_run(run, decisions()).await;
    let row = &plan.rows[0];
    assert_eq!(
        (row.outcome, row.refusal_code, row.refusal_field),
        (
            "refused",
            Some("end_before_contract_start"),
            Some("contract_end_date")
        )
    );
    assert_eq!(
        plan.review.blocking,
        usize::from(live),
        "{:?}",
        plan.review.items
    );
    if live {
        let mut answers = decisions();
        let left_out: Exclusion = serde_json::from_value(json!({
            "reason_code": "OTHER", "note": "synthetic"
        }))
        .unwrap();
        answers.exclusions.insert(row.source_key.clone(), left_out);
        plan = i.dry_run(run, answers).await;
    }
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(report.updated, 1);
    assert_eq!(ends(i, one).await, was);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_contract_end_before_the_recorded_start_holds_its_row_alone(pool: PgPool) {
    let i = loaded(pool).await;
    let (one, _, _) = i.person("Synthetic One").await;
    let started = "UPDATE employee_employment_profiles SET contract_start_date = '2026-01-01' \
                   WHERE employee_id = $1";
    (sqlx::query(started).bind(one).execute(&i.owner).await).unwrap();
    one_row_waits(&i, false).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn once_live_a_first_contract_end_before_the_start_holds_its_row_alone(pool: PgPool) {
    let i = loaded(pool).await;
    let (one, _, _) = i.person("Synthetic One").await;
    let started = "UPDATE employee_employment_profiles SET contract_start_date = '2026-01-01', \
                   contract_end_date = NULL WHERE employee_id = $1";
    (sqlx::query(started).bind(one).execute(&i.owner).await).unwrap();
    i.operating().await;
    one_row_waits(&i, true).await;
}

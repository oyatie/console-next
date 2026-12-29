// SPDX-License-Identifier: LicenseRef-Proprietary
//! An updated sheet for people on file, end to end: a mobile phone and the contract and
//! probation ends are written with their old and new value and go back with the run, and once
//! live what an order or a correction owns is held. The trial run names each before the apply.

use console_hr_adapter_postgres::corrections::SecondPersonContext;
use console_hr_adapter_postgres::import::rollback::RollbackRequest;
use console_hr_adapter_postgres::import::types::EmployeeImportDryRunSummary;
use console_hr_domain::import::detect::WorkbookMappingRequest;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, decisions, importer};
use crate::phone_untyped::phone;
use crate::second_upload::{FIRST, SECOND, roster};
use crate::shared;

pub(super) type Cells<'a> = &'a [(&'a str, &'a str)];

pub(super) async fn loaded(pool: PgPool) -> Importer {
    let i = importer(pool).await;
    shared::setup_headquarters(&i, i.f.branch).await;
    i.unit("Sales").await;
    i.load("first.xlsx", &[roster(&[FIRST, SECOND])], decisions())
        .await;
    i
}

/// The trial run of `person`'s identifying cells and the `changed` ones.
pub(super) async fn trial(
    i: &Importer,
    person: Cells<'_>,
    changed: Cells<'_>,
) -> (Uuid, EmployeeImportDryRunSummary) {
    let cells = [&person[..3], changed].concat();
    let sheet = roster(&[&cells]);
    let run = i
        .preview("again.xlsx", &[sheet], &WorkbookMappingRequest::default())
        .await
        .unwrap()
        .run_id;
    (run, i.dry_run(run, decisions()).await)
}

pub(super) async fn ends(i: &Importer, id: Uuid) -> (Option<String>, Option<String>) {
    sqlx::query_as(
        "SELECT contract_end_date::TEXT, probation_end_date::TEXT \
         FROM employee_employment_profiles WHERE employee_id = $1",
    )
    .bind(id)
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

/// `(field, old, new)` of the ledger rows a run wrote on one person.
async fn ledger(i: &Importer, run: Uuid, id: Uuid) -> Vec<(String, Option<Value>, Value)> {
    sqlx::query_as(
        "SELECT field, old_value, new_value FROM employee_corrections \
         WHERE import_run_id = $1 AND employee_id = $2 AND reason_code = 'IMPORT_APPLY' \
         ORDER BY field",
    )
    .bind(run)
    .bind(id)
    .fetch_all(&i.owner)
    .await
    .unwrap()
}

async fn undo(i: &Importer, run: Uuid) {
    let me = i.f.principal.clone();
    let preview = (i.f.hr.preview_import_rollback(me.clone(), run).await).unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    let request = RollbackRequest {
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
    (i.f.hr.rollback_import(me, run, request, None, solo).await).unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn before_go_live_a_changed_phone_and_end_dates_are_written_and_go_back(pool: PgPool) {
    let i = loaded(pool).await;
    let (one, _, _) = i.person("Synthetic One").await;
    let changed: Cells<'_> = &[
        ("phone", "010-9999-0000"),
        ("contract_end_date", "2028-03-03"),
        ("probation_end_date", "2024-09-03"),
    ];
    let (run, plan) = trial(&i, FIRST, changed).await;
    let row = serde_json::to_value(&plan.rows[0]).unwrap();
    assert_eq!((plan.update_candidates, plan.phone_unstored_rows), (1, 0));
    // The trial run says what changes from what; a phone only as its mask, and never stored.
    let fact = |field: &str, from: &str, to: &str| json!({"field": field, "from": from, "to": to});
    assert_eq!(
        row["facts"],
        json!([
            fact("contract_end_date", "2027-03-03", "2028-03-03"),
            fact("probation_end_date", "2024-06-03", "2024-09-03"),
            fact("phone", "010-••••-5678", "010-••••-0000"),
        ])
    );
    let stored = "SELECT count(*) FROM data_import_runs WHERE org_id = $1 \
                  AND dry_run_summary::TEXT LIKE '%0000\"%'";
    assert_eq!(i.count(stored).await, 0);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(phone(&i, one).await.as_deref(), Some("+821099990000"));
    assert_eq!(
        ends(&i, one).await,
        (Some("2028-03-03".into()), Some("2024-09-03".into()))
    );
    let wrote = |field: &str, from: &str, to: &str| (field.into(), Some(json!(from)), json!(to));
    assert_eq!(
        ledger(&i, run, one).await,
        [
            wrote("contract_end_date", "2027-03-03", "2028-03-03"),
            wrote("phone", "+821012345678", "+821099990000"),
            wrote("probation_end_date", "2024-06-03", "2024-09-03"),
        ]
    );
    undo(&i, run).await;
    assert_eq!(phone(&i, one).await.as_deref(), Some("+821012345678"));
    assert_eq!(
        ends(&i, one).await,
        (Some("2027-03-03".into()), Some("2024-06-03".into()))
    );
}

/// The second person came in with no employment type, so with no profile: the phone is theirs
/// all the same, and an employment type in the sheet makes the profile its dates need.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_first_phone_and_first_end_dates_are_recorded_and_go_back_to_none(pool: PgPool) {
    let i = loaded(pool).await;
    let (two, _, _) = i.person("Synthetic Two").await;
    let (run, plan) = trial(&i, SECOND, &[("phone", "010-1111-2222")]).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(phone(&i, two).await.as_deref(), Some("+821011112222"));
    undo(&i, run).await;
    assert_eq!(phone(&i, two).await, None);

    let typed: Cells<'_> = &[
        ("employment_type", "Contract"),
        ("phone", "010-1111-2222"),
        ("contract_end_date", "2027-01-01"),
    ];
    let (run, plan) = trial(&i, SECOND, typed).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(phone(&i, two).await.as_deref(), Some("+821011112222"));
    assert_eq!(ends(&i, two).await.0.as_deref(), Some("2027-01-01"));
    // The same sheet again changes nothing.
    let (_, again) = trial(&i, SECOND, typed).await;
    assert_eq!(again.rows[0].outcome, "unchanged", "{:?}", again.rows[0]);
    undo(&i, run).await;
    assert_eq!(phone(&i, two).await, None);
    let profiles = "SELECT count(*) FROM employee_employment_profiles WHERE org_id = $1";
    assert_eq!(i.count(profiles).await, 1, "only the first person's");
}

/// A profile recorded without an employment type (a registration may leave it out) takes the
/// sheet's, and an undo empties it again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_employment_type_fills_a_profile_that_has_none(pool: PgPool) {
    let i = loaded(pool).await;
    let (one, _, _) = i.person("Synthetic One").await;
    sqlx::query(
        "UPDATE employee_employment_profiles SET employment_type = NULL WHERE employee_id = $1",
    )
    .bind(one)
    .execute(&i.owner)
    .await
    .unwrap();
    let kind = "SELECT count(*) FROM employee_employment_profiles \
                WHERE org_id = $1 AND employment_type = 'REGULAR'";
    let (run, plan) = trial(&i, FIRST, &[("employment_type", "Regular")]).await;
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(i.count(kind).await, 1);
    undo(&i, run).await;
    assert_eq!(i.count(kind).await, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn once_live_a_title_and_recorded_dates_are_held_and_the_phone_is_written(pool: PgPool) {
    let i = loaded(pool).await;
    i.operating().await;
    let (one, _, _) = i.person("Synthetic One").await;
    let changed: Cells<'_> = &[
        ("job", "Buying"),
        ("position", "Manager"),
        ("phone", "010-9999-0000"),
        ("contract_end_date", "2028-03-03"),
        ("probation_end_date", "2024-09-03"),
        ("leave_start_date", "2026-09-01"),
        ("leave_type", "Other"),
    ];
    let (run, plan) = trial(&i, FIRST, changed).await;
    let held: Vec<_> = (plan.rows[0].deferred.iter())
        .map(|d| (d.field, d.route, d.to.as_deref().unwrap_or_default()))
        .collect();
    assert_eq!(
        held,
        [
            ("position", "lifecycle_transfer", "Manager"),
            ("contract_end_date", "lifecycle", "2028-03-03"),
            ("probation_end_date", "correction", "2024-09-03"),
            ("leave_start_date", "leave", "2026-09-01"),
            ("leave_type", "leave", "OTHER"),
        ]
    );
    let review: Vec<_> = (plan.review.items.iter())
        .filter(|item| item.reason == "deferred_change")
        .filter_map(|item| item.field)
        .collect();
    assert_eq!(review.len(), held.len(), "each is listed for review");
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    // The result names each too, now and when the run is opened again.
    let named = serde_json::to_value(&report).unwrap()["held_rows"].clone();
    let row = &named[0];
    assert_eq!(
        (
            &row["source_key"],
            &row["name"],
            &row["employee_id"],
            &row["employee_number"]
        ),
        (
            &json!(plan.rows[0].source_key),
            &json!("Synthetic One"),
            &json!(one),
            &json!(plan.rows[0].employee_number)
        )
    );
    assert_eq!(
        row["deferred"][0],
        json!({"field": "position", "from": "Staff", "to": "Manager", "route": "lifecycle_transfer"})
    );
    assert_eq!(row["deferred"].as_array().map(Vec::len), Some(held.len()));
    let record = (i.f.hr.import_run(i.f.principal.clone(), run).await).unwrap();
    assert_eq!(record.apply_summary.unwrap()["held_changes"], held.len());
    let (job, position): (Option<String>, Option<String>) =
        sqlx::query_as("SELECT job, position FROM employees WHERE id = $1")
            .bind(one)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    assert_eq!(
        (job.as_deref(), position.as_deref()),
        (Some("Buying"), Some("Staff"))
    );
    assert_eq!(
        ends(&i, one).await,
        (Some("2027-03-03".into()), Some("2024-06-03".into()))
    );
    assert_eq!(phone(&i, one).await.as_deref(), Some("+821099990000"));
    // Undone while nobody changed it since; a later change of the number holds the undo.
    let blocked = async || {
        let me = i.f.principal.clone();
        let preview = i.f.hr.preview_import_rollback(me, run).await.unwrap();
        (preview.blockers.into_iter())
            .filter_map(|b| b.field)
            .collect::<Vec<_>>()
    };
    assert!(blocked().await.is_empty());
    let later = "UPDATE employee_employment_profiles SET phone_e164 = '+821022223333' WHERE employee_id = $1";
    sqlx::query(later)
        .bind(one)
        .execute(&i.owner)
        .await
        .unwrap();
    assert_eq!(blocked().await, ["phone"]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_equal_phone_is_no_change_and_the_uploaders_own_is_kept(pool: PgPool) {
    let i = loaded(pool).await;
    let (one, _, _) = i.person("Synthetic One").await;
    let (_, same) = trial(&i, FIRST, &[("phone", "+82 10 1234 5678")]).await;
    assert_eq!(
        (same.rows[0].outcome, same.phone_unstored_rows),
        ("unchanged", 0)
    );
    sqlx::query("UPDATE users SET employee_id = $1 WHERE id = $2")
        .bind(one)
        .bind(*i.f.principal.user_id.as_uuid())
        .execute(&i.owner)
        .await
        .unwrap();
    // Their own number, unchanged in the sheet, is nothing to report.
    let (_, same) = trial(&i, FIRST, &[("phone", "010-1234-5678")]).await;
    assert_eq!(same.phone_unstored_rows, 0);
    let (run, plan) = trial(&i, FIRST, &[("phone", "010-9999-0000")]).await;
    assert_eq!(
        (plan.rows[0].outcome, plan.phone_unstored_rows),
        ("unchanged", 1)
    );
    let said = (plan.review.items.iter()).any(|item| item.reason == "phone_unstored");
    assert!(said, "{:?}", plan.review.items);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(phone(&i, one).await.as_deref(), Some("+821012345678"));
}

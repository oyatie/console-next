// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person without a known employment type: the contract end and probation end their first file
//! gives are kept in a profile without a type, as registering them on the page makes one; a later
//! file that names the type fills it in; and undoing either file takes back what it recorded,
//! before and after go-live. People and numbers are synthetic.

use console_hr_adapter_postgres::corrections::SecondPersonContext;
use console_hr_adapter_postgres::import::rollback::{
    RollbackCredentials, RollbackRequest, rollback_binding,
};
use console_hr_domain::import::detect::WorkbookMappingRequest;
use console_platform_test_support::soft_passkey::passkey_service;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::synthetic_identity::synthetic_rrn;
use crate::harness::{Importer, decisions, importer, table};

const ENDS: [&str; 2] = ["2027-03-03", "2024-06-03"];

/// Applies a file naming one person, with the employment type column only when `kind` is given;
/// the run, and whether it brought them in or changed them.
async fn applied(i: &Importer, number: &str, kind: Option<&str>, ends: [&str; 2]) -> (Uuid, Value) {
    let rrn = synthetic_rrn(number);
    let mut header = vec![
        "name",
        "rrn",
        "employee_number",
        "hire_date",
        "phone",
        "contract_end_date",
        "probation_end_date",
    ];
    let mut row = vec![
        "Synthetic One",
        &rrn,
        number,
        "2024-03-04",
        "010-1234-5678",
        ends[0],
        ends[1],
    ];
    if let Some(kind) = kind {
        header.push("employment_type");
        row.push(kind);
    }
    let sheet = table("People", 0, &[&header, &row]);
    let run = (i.preview("people.xlsx", &[sheet], &WorkbookMappingRequest::default()))
        .await
        .unwrap()
        .run_id;
    let plan = i.dry_run(run, decisions()).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    let planned = json!([
        plan.insert_candidates,
        plan.update_candidates,
        plan.unchanged_rows
    ]);
    let report = i.apply(run, &plan.dry_run_digest).await.unwrap();
    assert_eq!(
        json!([report.inserted, report.updated]),
        json!([planned[0], planned[1]]),
        "the receipt counts what the trial run announced"
    );
    (run, planned)
}

/// Each profile: type, contract end, probation end, phone.
async fn profiles(i: &Importer) -> Value {
    sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(jsonb_build_array( \
           employment_type, contract_end_date, probation_end_date, phone_e164)), '[]') \
         FROM employee_employment_profiles WHERE org_id = $1",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

/// What the import's ledger says about the employment type, oldest first.
async fn typed(i: &Importer) -> Value {
    sqlx::query_scalar(
        "SELECT COALESCE(jsonb_agg(jsonb_build_array(reason_code, old_value, new_value) \
           ORDER BY created_at, id), '[]') \
         FROM employee_corrections WHERE org_id = $1 AND field = 'employment_type'",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap()
}

/// Undoes `run` as its only operator: with a reason and their passkey once live.
pub(super) async fn undo(i: &Importer, run: Uuid) {
    let user = || i.f.principal.clone();
    let preview = i.f.hr.preview_import_rollback(user(), run).await.unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    let live = preview.mode == "GOVERNED";
    let digest = preview.preview_digest;
    let step_up = if live {
        let mut key = crate::rrn_governed::key(&i.owner, i).await;
        let binding = rollback_binding(run, &digest);
        Some(crate::rrn_governed::proof(&i.owner, i, &mut key, binding).await)
    } else {
        None
    };
    let request = RollbackRequest {
        preview_digest: digest,
        acknowledged: true,
        reason_code: Some("WRONG_FILE".into()),
        note: None,
        step_up,
    };
    let credentials = live.then(|| RollbackCredentials {
        passkeys: Some(passkey_service()),
        idempotency_key: Uuid::new_v4().to_string(),
    });
    let solo = SecondPersonContext {
        other_eligible_holders: 0,
        sole_holder_refuse: false,
        routed: false,
    };
    (i.f.hr
        .rollback_import(user(), run, request, credentials, solo))
    .await
    .unwrap();
}

/// No type column, and a word nobody matched that is left for later.
async fn dates_kept(i: &Importer, kind: Option<&str>) {
    let (run, planned) = applied(i, "S-1", kind, ENDS).await;
    assert_eq!(planned, json!([1, 0, 0]));
    let kept = json!([[null, ENDS[0], ENDS[1], "+821012345678"]]);
    assert_eq!(profiles(i).await, kept);
    let counted: i64 = sqlx::query_scalar(
        "SELECT sum((after_snap#>>'{recorded,profiles_created}')::bigint)::bigint \
         FROM audit_events WHERE org_id = $1",
    )
    .bind(i.org())
    .fetch_one(&i.owner)
    .await
    .unwrap();
    assert_eq!(counted, 1, "the audit row counts the profile");
    undo(i, run).await;
    assert_eq!(profiles(i).await, json!([]));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_dates_of_a_first_file_without_a_type_column_are_kept(pool: PgPool) {
    dates_kept(&importer(pool).await, None).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_dates_beside_an_unknown_type_left_for_later_are_kept(pool: PgPool) {
    dates_kept(&importer(pool).await, Some("Special Contract")).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_dates_are_kept_and_taken_back_after_go_live(pool: PgPool) {
    let i = importer(pool).await;
    i.operating().await;
    dates_kept(&i, None).await;
}

/// The first file gives the dates, a later one the type: each undo takes back its own.
async fn type_filled(i: &Importer) {
    let (first, _) = applied(i, "S-1", None, ENDS).await;
    let (second, planned) = applied(i, "S-1", Some("CONTRACT"), ENDS).await;
    assert_eq!(planned, json!([0, 1, 0]));
    let all = json!([["CONTRACT", ENDS[0], ENDS[1], "+821012345678"]]);
    assert_eq!(profiles(i).await, all);
    assert_eq!(typed(i).await, json!([["IMPORT_APPLY", null, "CONTRACT"]]));
    let (_, again) = applied(i, "S-1", Some("CONTRACT"), ENDS).await;
    assert_eq!(again, json!([0, 0, 1]), "nothing is left to change");
    undo(i, second).await;
    let before = json!([[null, ENDS[0], ENDS[1], "+821012345678"]]);
    assert_eq!(profiles(i).await, before);
    undo(i, first).await;
    assert_eq!(profiles(i).await, json!([]));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_type_named_by_a_later_file_is_filled_in(pool: PgPool) {
    type_filled(&importer(pool).await).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_type_filled_in_after_go_live_is_taken_back(pool: PgPool) {
    let i = importer(pool).await;
    i.operating().await;
    type_filled(&i).await;
}

/// Orders change the type after a file wrote it, into a profile that had none or into a new one:
/// the undo is held, also when the type reads the same again or the day is still to come.
async fn held_by_orders(i: &Importer, ends: [&str; 2], kind: &str, orders: &[(i64, &str)]) {
    applied(i, "S-1", None, ends).await;
    let (run, planned) = applied(i, "S-1", Some(kind), ends).await;
    assert_eq!(planned, json!([0, 1, 0]));
    let held = async || {
        let preview = i.f.hr.preview_import_rollback(i.f.principal.clone(), run);
        serde_json::to_value(preview.await.unwrap().blockers).unwrap()
    };
    assert_eq!(held().await, json!([]));
    let (person, _, _) = i.person("Synthetic One").await;
    let today = time::OffsetDateTime::now_utc().date();
    for (days, to) in orders.iter().copied() {
        let end = (to == "CONTRACT").then_some(ENDS[0]);
        let order = json!({
            "event_type": "EMPLOYMENT_TYPE_CHANGE", "comment": "synthetic",
            "effective_date": (today + time::Duration::days(days)).to_string(),
            "to_employment_type": to, "contract_end_date": end,
        });
        let order = serde_json::from_value(order).unwrap();
        let key = Uuid::new_v4().to_string();
        (i.f.hr
            .record_lifecycle_event(i.f.principal.clone(), person, key, order))
        .await
        .unwrap();
    }
    assert_eq!(held().await[0]["kind"], "changed_since");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_type_filled_in_and_changed_back_by_orders_is_not_taken_back(pool: PgPool) {
    let i = importer(pool).await;
    i.operating().await;
    held_by_orders(&i, ENDS, "CONTRACT", &[(-2, "REGULAR"), (-1, "CONTRACT")]).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_type_that_made_the_profile_and_was_changed_back_is_not_taken_back(pool: PgPool) {
    let i = importer(pool).await;
    i.operating().await;
    held_by_orders(
        &i,
        ["", ""],
        "REGULAR",
        &[(-2, "CONTRACT"), (-1, "REGULAR")],
    )
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_type_filled_in_with_a_change_to_come_is_not_taken_back(pool: PgPool) {
    let i = importer(pool).await;
    i.operating().await;
    held_by_orders(&i, ENDS, "CONTRACT", &[(30, "REGULAR")]).await;
}

/// Someone registered on the page without a type has a profile already: the file fills it.
async fn registered_first(i: &Importer) {
    let body = serde_json::from_value(json!({
        "name": "Synthetic One", "hire_date": "2024-03-04", "phone": "010-1234-5678",
        "employee_number": "S-1", "idempotency_key": "untyped"
    }))
    .unwrap();
    i.f.create(body).await.unwrap();
    let registered = json!([[null, null, null, "+821012345678"]]);
    assert_eq!(profiles(i).await, registered);
    let (run, planned) = applied(i, "S-1", Some("REGULAR"), ["", ""]).await;
    assert_eq!(planned, json!([0, 1, 0]));
    assert_eq!(
        profiles(i).await,
        json!([["REGULAR", null, null, "+821012345678"]])
    );
    assert_eq!(typed(i).await, json!([["IMPORT_APPLY", null, "REGULAR"]]));
    undo(i, run).await;
    assert_eq!(profiles(i).await, registered);
    assert_eq!(
        typed(i).await,
        json!([
            ["IMPORT_APPLY", null, "REGULAR"],
            ["IMPORT_ROLLBACK", "REGULAR", null]
        ])
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_file_fills_in_the_type_of_someone_registered_on_the_page(pool: PgPool) {
    registered_first(&importer(pool).await).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_type_filled_in_for_someone_registered_is_taken_back_after_go_live(pool: PgPool) {
    let i = importer(pool).await;
    i.operating().await;
    registered_first(&i).await;
}

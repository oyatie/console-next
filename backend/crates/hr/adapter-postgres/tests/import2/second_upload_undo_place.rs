// SPDX-License-Identifier: LicenseRef-Proprietary
//! Undoing the place a later file gave someone on file: work that came after it stands on that
//! place and holds the undo, each kind by name; without any, the record is as the file found it.
//! Names and companies are synthetic.

use console_hr_adapter_postgres::import::unplaced::UnplacedQuery;
use console_hr_adapter_postgres::lifecycle::requests::CreateEmployeeLifecycleEventRequest;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, importer};
use crate::setup_org::{dry, roster};
use crate::untyped_profile::undo;

pub(crate) const OFFICE: &str = "Head office";

/// One person of the roster, with these three cells for the legal entity, workplace and department.
fn one(place: [&str; 3]) -> Vec<Vec<String>> {
    let mut rows = roster(1)[..2].to_vec();
    for (cell, text) in rows[1][4..7].iter_mut().zip(place) {
        *cell = text.into();
    }
    rows
}

pub(crate) async fn applied(i: &Importer, file: &str, place: [&str; 3]) -> Uuid {
    let (run, plan) = dry(i, file, &one(place)).await;
    assert_eq!(plan.review.blocking, 0, "{:?}", plan.review.items);
    i.apply(run, &plan.dry_run_digest).await.unwrap();
    run
}

/// A live company with one workplace, and a person nobody placed; their id.
pub(crate) async fn unplaced(i: &Importer, department: &str) -> Uuid {
    i.operating().await;
    applied(i, "people.xlsx", ["", "", department]).await;
    let registered = (crate::file_place::ENTITY, "000211-0006241", "000-81-00009");
    crate::file_place::entity(i, registered, OFFICE).await;
    i.person(&roster(1)[1][0]).await.0
}

/// What the undo of `run` would do, as the page reads it.
pub(crate) async fn previewed(i: &Importer, run: Uuid) -> Value {
    let preview = i.f.hr.preview_import_rollback(i.f.principal.clone(), run);
    serde_json::to_value(preview.await.unwrap()).unwrap()
}

/// `[kind, field]` of what holds the undo of `run`, in order.
pub(crate) async fn blocked(i: &Importer, run: Uuid) -> Value {
    let preview = previewed(i, run).await;
    let mut held: Vec<_> = (preview["blockers"].as_array().unwrap().iter())
        .map(|b| json!([b["kind"], b["field"]]))
        .collect();
    held.sort_by_key(ToString::to_string);
    json!(held)
}

/// Rows of the later flows, written past their own guards: only that they exist matters here.
pub(crate) async fn seed(i: &Importer, person: Uuid, rows: &str) {
    let sql = (rows.replace("{O}", &i.org().to_string()))
        .replace("{E}", &person.to_string())
        .replace("{U}", &i.f.principal.user_id.as_uuid().to_string());
    let mut tx = i.owner.begin().await.unwrap();
    let sql = format!("SET LOCAL session_replication_role = replica; {sql}");
    sqlx::raw_sql(sqlx::AssertSqlSafe(sql))
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

const PUNCH: &str = "INSERT INTO employee_attendance_records \
    (org_id, employee_id, actor_user_id, kind, state_after, idempotency_key) \
    VALUES ('{O}', '{E}', '{U}', 'CLOCK_IN', 'CLOCKED_IN', gen_random_uuid()::TEXT);";
pub(crate) const EXIT: &str = "INSERT INTO employee_exit_cases \
    (org_id, employee_id, effective_exit_date, site_manager_note, reported_by) \
    VALUES ('{O}', '{E}', '2030-12-31', 'synthetic', '{U}');";
pub(crate) const PAYROLL: &str = "INSERT INTO payroll_draft_lines \
    (org_id, run_id, employee_id, employee_source_key, employee_display_name, employee_company) \
    VALUES ('{O}', gen_random_uuid(), '{E}', 'one', 'Synthetic One', 'Synthetic Works');";
const LEAVE: &str = "INSERT INTO leave_requests \
    (org_id, branch_id, requester_user_id, subject_employee_id, leave_type, days, start_date, \
     end_date, status, decided_by, decided_at, charge_state, charge_units, charge_review_reasons) \
    VALUES ('{O}', gen_random_uuid(), gen_random_uuid(), '{E}', 'annual', 1, '2026-10-01', \
     '2026-10-01', 'approved', '{U}', now(), 'legacy_unverified', 1, '{}');";
/// A day typed on the attendance page, and one whose whole entry was undone again.
pub(crate) const TYPED: &str = "WITH batch AS (INSERT INTO attendance_batches \
    (org_id, source, evidence_kind, cells, created_by, idempotency_key, request_fingerprint, \
     undone_at, undone_by, undo_reason) \
    VALUES ('{O}', 'MANUAL', 'OTHER', 1, '{U}', gen_random_uuid()::TEXT, repeat('a', 64), \
     {undone}) RETURNING id) \
    INSERT INTO attendance_entries (org_id, batch_id, employee_id, work_date, kind, created_by) \
    SELECT '{O}', id, '{E}', '2026-09-02', 'ABSENT', '{U}' FROM batch;";

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn later_work_holds_the_undo_of_a_place_and_says_which(pool: PgPool) {
    let i = importer(pool).await;
    let person = unplaced(&i, "").await;
    // Work from before the place does not stand on it, nor does a day that was undone.
    seed(&i, person, PUNCH).await;
    let run = applied(&i, "places.xlsx", ["", OFFICE, ""]).await;
    let undone = TYPED.replace("{undone}", "now(), '{U}', 'synthetic'");
    seed(&i, person, &undone).await;
    assert_eq!(blocked(&i, run).await, json!([]));

    let typed = TYPED.replace("{undone}", "NULL, NULL, NULL");
    let mut held = Vec::new();
    for (kind, rows) in [
        ("attendance", typed.as_str()),
        ("attendance", PUNCH),
        ("exit", EXIT),
        ("leave", LEAVE),
        ("payroll", PAYROLL),
    ] {
        seed(&i, person, rows).await;
        held.push(json!(["work_record", kind]));
        held.dedup();
        assert_eq!(blocked(&i, run).await, json!(held), "{kind}");
    }
    // Each says who it is about, by name.
    let blockers = previewed(&i, run).await["blockers"].take();
    let who = |b: &Value| b["employee_name"] == roster(1)[1][0].as_str();
    assert!(blockers.as_array().unwrap().iter().all(who), "{blockers}");
}

/// A move on the record page after the file placed them: its department is not taken away.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_given_by_hand_holds_the_undo_of_the_place(pool: PgPool) {
    let i = importer(pool).await;
    let person = unplaced(&i, "").await;
    let run = applied(&i, "places.xlsx", ["", OFFICE, ""]).await;
    let team = i.unit("Added team").await;
    let yesterday = time::OffsetDateTime::now_utc().date() - time::Duration::days(1);
    let body: CreateEmployeeLifecycleEventRequest = serde_json::from_value(json!({
        "event_type": "TRANSFER", "effective_date": yesterday.to_string(),
        "to_org_unit_id": team, "to_org_unit": "Added team", "comment": "synthetic",
    }))
    .unwrap();
    let key = Uuid::new_v4().to_string();
    (i.f.hr
        .record_lifecycle_event(i.f.principal.clone(), person, key, body))
    .await
    .unwrap();
    let held = blocked(&i, run).await;
    let names = |blocker: Value| held.as_array().unwrap().contains(&blocker);
    assert!(names(json!(["work_record", "order"])), "{held}");
    assert!(names(json!(["changed_since", "workplace"])), "{held}");
}

/// The department text of the first file waits on the unplaced list again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_first_files_department_text_comes_back(pool: PgPool) {
    let i = importer(pool).await;
    let waiting = async || {
        let list = (i.f.hr).import_unplaced(i.f.principal.clone(), UnplacedQuery::default());
        let list = serde_json::to_value(list.await.unwrap()).unwrap();
        json!([list["count"], list["items"][0]["source_org_unit"]])
    };
    unplaced(&i, "Team of the first file").await;
    let before = waiting().await;
    assert_eq!(before, json!([1, "Team of the first file"]));
    let run = applied(&i, "places.xlsx", ["", OFFICE, "Team of the second file"]).await;
    assert_eq!(waiting().await, json!([1, "Team of the second file"]));
    undo(&i, run).await;
    assert_eq!(waiting().await, before);
}

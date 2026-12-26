// SPDX-License-Identifier: LicenseRef-Proprietary
//! Work after a place holds the undo of the file that gave it, and no longer does once that work
//! was itself taken back: a closed exit case, a payroll line off its run, a day voided on the
//! attendance page, a rescinded order. The file then undoes. Names and companies are synthetic.

use console_hr_adapter_postgres::lifecycle::requests::CreateEmployeeLifecycleEventRequest;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::{Importer, importer};
use crate::second_upload_undo_place::{
    EXIT, OFFICE, PAYROLL, TYPED, applied, blocked, seed, unplaced,
};
use crate::setup_org::{PLACED, count};
use crate::untyped_profile::undo;

#[path = "../support/lifecycle_grant.rs"]
mod lifecycle_grant;

/// A live company and somebody a second file gave their first place; their id and that run.
async fn placed(pool: PgPool) -> (Importer, Uuid, Uuid) {
    let i = importer(pool).await;
    let person = unplaced(&i, "").await;
    let run = applied(&i, "places.xlsx", ["", OFFICE, ""]).await;
    assert_eq!(blocked(&i, run).await, json!([]));
    (i, person, run)
}

/// Writes each step's rows and says whether `kind` holds the undo after it; the last step frees it.
async fn walk(pool: PgPool, kind: &str, steps: &[(&str, bool)]) {
    let (i, person, run) = placed(pool).await;
    for (n, (rows, holds)) in steps.iter().enumerate() {
        seed(&i, person, rows).await;
        let held = if *holds {
            json!([["work_record", kind]])
        } else {
            json!([])
        };
        assert_eq!(blocked(&i, run).await, held, "step {n}");
    }
    undo(&i, run).await;
    assert_eq!(count(&i, PLACED).await, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_exit_case_holds_until_it_is_rejected_or_cancelled(pool: PgPool) {
    let closed = |status: &str| {
        format!(
            "UPDATE employee_exit_cases SET status = '{status}', closed_by = '{{U}}', \
             closed_at = now() WHERE employee_id = '{{E}}' AND closed_at IS NULL;"
        )
    };
    let (rejected, cancelled) = (closed("REJECTED"), closed("CANCELLED"));
    let steps = [
        (EXIT, true),
        (rejected.as_str(), false),
        (EXIT, true),
        (cancelled.as_str(), false),
    ];
    walk(pool, "exit", &steps).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_payroll_line_holds_until_it_leaves_its_run(pool: PgPool) {
    let void = "UPDATE payroll_draft_lines SET calculation_status = 'VOID' \
                WHERE employee_id = '{E}';";
    walk(pool, "payroll", &[(PAYROLL, true), (void, false)]).await;
}

/// A day typed, typed over and voided; the void undone, the day stands again.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_typed_day_holds_until_it_is_taken_back(pool: PgPool) {
    let typed = TYPED.replace("{undone}", "NULL, NULL, NULL");
    let void = "WITH batch AS (INSERT INTO attendance_batches \
        (org_id, source, evidence_kind, cells, created_by, idempotency_key, request_fingerprint) \
        VALUES ('{O}', 'VOID', 'OTHER', 1, '{U}', gen_random_uuid()::TEXT, repeat('b', 64)) \
        RETURNING id) \
        INSERT INTO attendance_entries \
        (org_id, batch_id, employee_id, work_date, kind, created_by, supersedes_id, reason) \
        SELECT '{O}', batch.id, '{E}', e.work_date, 'VOID', '{U}', e.id, 'synthetic' FROM batch, \
        (SELECT id, work_date FROM attendance_entries ORDER BY created_at DESC LIMIT 1) e;";
    let void_undone = "UPDATE attendance_batches SET undone_at = now(), undone_by = '{U}', \
        undo_reason = 'synthetic' WHERE source = 'VOID';";
    let steps = [
        (typed.as_str(), true),
        (typed.as_str(), true),
        (void, false),
        (void_undone, true),
        (void, false),
    ];
    walk(pool, "attendance", &steps).await;
}

/// A promotion and a move, each through the record page and each rescinded there.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_order_holds_until_it_is_rescinded(pool: PgPool) {
    let (i, person, run) = placed(pool).await;
    lifecycle_grant::grant(&i.owner, i.org(), *i.f.principal.user_id.as_uuid()).await;
    let team = i.unit("Added team").await;
    let yesterday = time::OffsetDateTime::now_utc().date() - time::Duration::days(1);
    for (kind, to) in [
        ("PROMOTE", json!({"to_position": "Manager"})),
        (
            "TRANSFER",
            json!({"to_org_unit_id": team, "to_org_unit": "Added team"}),
        ),
    ] {
        let mut body = json!({
            "event_type": kind, "effective_date": yesterday.to_string(), "comment": "synthetic",
        });
        (body.as_object_mut().unwrap()).extend(to.as_object().unwrap().clone());
        let body: CreateEmployeeLifecycleEventRequest = serde_json::from_value(body).unwrap();
        let key = Uuid::new_v4().to_string();
        (i.f.hr
            .record_lifecycle_event(i.f.principal.clone(), person, key, body))
        .await
        .unwrap();
        let held = blocked(&i, run).await;
        let order = json!(["work_record", "order"]);
        assert!(held.as_array().unwrap().contains(&order), "{kind}: {held}");
        let order: Uuid = sqlx::query_scalar(
            "SELECT id FROM employee_lifecycle_events WHERE employee_id = $1 AND event_type = $2",
        )
        .bind(person)
        .bind(kind)
        .fetch_one(&i.owner)
        .await
        .unwrap();
        let why =
            json!({"reason_code": "INPUT_ERROR", "note": "synthetic", "confirm_cascades": true});
        let why = serde_json::from_value(why).unwrap();
        (i.f.hr
            .rescind_lifecycle_event(i.f.principal.clone(), person, order, why))
        .await
        .unwrap();
        assert_eq!(blocked(&i, run).await, json!([]), "{kind}");
    }
    undo(&i, run).await;
    assert_eq!(count(&i, PLACED).await, 0);
}

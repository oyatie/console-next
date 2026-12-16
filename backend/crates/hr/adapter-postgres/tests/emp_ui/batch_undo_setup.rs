// SPDX-License-Identifier: LicenseRef-Proprietary
//! Owner rule: during SETUP a bulk appointment is recorded, and undone, with no reason or note
//! asked; after go-live the same request without one is refused.

use console_hr_adapter_postgres::lifecycle::requests::BulkEmployeeLifecycleEventRequest;
use console_hr_adapter_postgres::lifecycle::void::RescindLifecycleEventRequest;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{Fixture, fixture, status, uuid};

async fn batch(f: &Fixture) -> Uuid {
    let ids = [f.employee().await];
    let body: BulkEmployeeLifecycleEventRequest = serde_json::from_value(json!({
        "event_type": "APPOINT", "employee_ids": ids, "to_job": "Synthetic duties",
        "effective_date": "2027-03-01", "comment": "setup reason check"
    }))
    .unwrap();
    let done =
        f.hr.bulk_lifecycle_events(f.ops.clone(), Uuid::new_v4().to_string(), body)
            .await
            .unwrap();
    uuid(&done["batch_id"])
}

fn undo() -> RescindLifecycleEventRequest {
    serde_json::from_value(json!({ "confirm_cascades": true })).unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_batch_undo_without_a_reason_is_accepted(pool: PgPool) {
    let f = fixture(pool, false).await;
    let batch = batch(&f).await;
    f.hr.rescind_lifecycle_batch(f.ops.clone(), batch, undo())
        .await
        .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_batch_undo_without_a_reason_is_refused(pool: PgPool) {
    let f = fixture(pool, true).await;
    let batch = batch(&f).await;
    let refused =
        f.hr.rescind_lifecycle_batch(f.ops.clone(), batch, undo())
            .await
            .unwrap_err();
    assert_eq!(status(&refused), (422, "reason_code_invalid"));
}

/// A bulk appointment sent with no note: in setup it records the setup reason.
async fn unexplained(
    f: &Fixture,
) -> Result<serde_json::Value, console_hr_adapter_postgres::HrError> {
    let ids = [f.employee().await];
    let body: BulkEmployeeLifecycleEventRequest = serde_json::from_value(json!({
        "event_type": "APPOINT", "employee_ids": ids, "to_job": "Synthetic duties",
        "effective_date": "2027-03-01", "comment": ""
    }))
    .unwrap();
    f.hr.bulk_lifecycle_events(f.ops.clone(), Uuid::new_v4().to_string(), body)
        .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_setup_bulk_appointment_without_a_note_records_the_setup_reason(pool: PgPool) {
    let f = fixture(pool, false).await;
    let done = unexplained(&f).await.unwrap();
    let reasons: Vec<Option<String>> =
        sqlx::query_scalar("SELECT reason_code FROM employee_lifecycle_events WHERE batch_id = $1")
            .bind(uuid(&done["batch_id"]))
            .fetch_all(&f.owner)
            .await
            .unwrap();
    assert_eq!(reasons, [Some("SETUP_ENTRY".to_owned())]);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_bulk_appointment_without_a_note_is_refused(pool: PgPool) {
    let f = fixture(pool, true).await;
    let refused = unexplained(&f).await.unwrap_err();
    assert_eq!(
        (status(&refused), refused.message.as_str()),
        ((422, "validation"), "comment is required")
    );
}

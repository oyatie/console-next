// SPDX-License-Identifier: LicenseRef-Proprietary
//! Owner rule: during SETUP a bulk appointment is undone with no reason asked; after go-live
//! the same undo without a reason is refused.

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

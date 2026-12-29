// SPDX-License-Identifier: LicenseRef-Proprietary
//! An undone import after go-live takes back the starts it recorded, with their tasks and filings.
use super::*;
use crate::import_hires::{live, opened, started};
use crate::shared::setup_headquarters;
use console_hr_adapter_postgres::import::rollback::{RollbackCredentials, rollback_binding};
use console_platform_test_support::soft_passkey::{SoftKey, passkey_service};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_undone_import_takes_back_a_recorded_start_like_a_planned_one(pool: PgPool) {
    let i = importer(pool).await;
    setup_headquarters(&i, i.f.branch).await;
    live(&i).await;
    let (run, people) = started(&i, "UNDO", &[-3, 5]).await;
    let preview =
        i.f.hr
            .preview_import_rollback(i.f.principal.clone(), run)
            .await
            .unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    let mut key = SoftKey::enroll(&i.owner, i.f.principal.org_id, i.f.principal.user_id).await;
    let mut body = command(&preview.preview_digest);
    body.step_up =
        Some(signed_step_up(&i, &mut key, rollback_binding(run, &preview.preview_digest)).await);
    let credentials = RollbackCredentials {
        passkeys: Some(passkey_service()),
        idempotency_key: Uuid::new_v4().to_string(),
    };
    let outcome =
        i.f.hr
            .rollback_import(i.f.principal.clone(), run, body, Some(credentials), SOLO)
            .await
            .unwrap();
    assert_eq!(outcome.status, "ROLLED_BACK");
    for person in people {
        let left = opened(&i, person).await;
        assert_eq!(left["cases"][0]["state"], "CANCELLED", "{left}");
        let tasks = left["tasks"].as_array().unwrap();
        assert!(
            tasks
                .iter()
                .all(|t| t["status"] != "OPEN" && t["status"] != "PENDING_TRIGGER"),
            "{left}"
        );
        // The recorded start stays on file with the entry that takes it back; the planned one is cancelled.
        let standing: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM employee_lifecycle_events l WHERE l.employee_id = $1 \
               AND l.event_type = 'ONBOARD' AND l.state IN ('APPLIED', 'SCHEDULED') \
               AND NOT EXISTS (SELECT 1 FROM employee_lifecycle_events v WHERE v.voids_event_id = l.id)",
        )
        .bind(person)
        .fetch_one(&i.owner)
        .await
        .unwrap();
        assert_eq!(standing, 0, "{left}");
    }
}

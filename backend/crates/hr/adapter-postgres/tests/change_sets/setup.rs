// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup asks no note: a change set line drafted without one commits with the setup reason;
//! after go-live the same line is refused as it is drafted, and one drafted in setup at its commit.

use console_hr_adapter_postgres::change_sets::PutChangeSetLineRequest;
use console_hr_adapter_postgres::clock::today_kst;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use super::{fixture, key, promote, signed};

fn blank(employee_id: Uuid) -> PutChangeSetLineRequest {
    serde_json::from_value(json!({
        "employee_id": employee_id,
        "to_position": "Lead",
        "effective_date": today_kst().to_string(),
        "comment": "",
    }))
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_line_without_a_note_commits_in_setup_and_is_refused_after_go_live(pool: PgPool) {
    let f = fixture(pool).await;
    let set =
        f.hr.open_change_set(f.me.clone(), promote())
            .await
            .unwrap()
            .summary
            .id;
    f.hr.put_change_set_line(f.me.clone(), set, blank(f.a))
        .await
        .unwrap();
    f.hr.commit_change_set(f.me.clone(), set, key(), signed())
        .await
        .unwrap();
    // A line drafted without a note in setup and committed after go-live is refused at the commit.
    let held =
        f.hr.open_change_set(f.me.clone(), promote())
            .await
            .unwrap()
            .summary
            .id;
    f.hr.put_change_set_line(f.me.clone(), held, blank(f.b))
        .await
        .unwrap();
    let reason: Option<String> = sqlx::query_scalar(
        "SELECT reason_code FROM employee_lifecycle_events WHERE employee_id = $1 AND event_type = 'PROMOTE'",
    )
    .bind(f.a)
    .fetch_one(&f.owner)
    .await
    .unwrap();
    assert_eq!(reason.as_deref(), Some("SETUP_ENTRY"));

    sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING' WHERE org_id = $1")
        .bind(*f.me.org_id.as_uuid())
        .execute(&f.owner)
        .await
        .unwrap();
    let late =
        f.hr.commit_change_set(f.me.clone(), held, key(), signed())
            .await
            .unwrap_err();
    assert_eq!(late.code, "bulk_lifecycle_refused");
    let lines = *late.refusals.unwrap_or_default();
    assert_eq!(lines[0]["message"].as_str(), Some("comment is required"));
    // After go-live a line without a note is refused as it is drafted.
    let refused =
        f.hr.put_change_set_line(f.me.clone(), held, blank(f.a))
            .await
            .unwrap_err();
    assert_eq!(
        (refused.status.as_u16(), refused.message.as_str()),
        (422, "comment is required")
    );
}

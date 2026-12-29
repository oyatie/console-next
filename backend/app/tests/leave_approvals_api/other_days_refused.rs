// SPDX-License-Identifier: LicenseRef-Proprietary
//! What asking for another day is refused for, before the applicant hears of it.
use crate::{
    other_days::{monday, refused},
    world::*,
};
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use time::{Duration, macros::date};
use uuid::Uuid;

/// The requester's account goes over to the teammate's record.
const RELINK: [&str; 2] = [
    "UPDATE users SET employee_id = NULL WHERE org_id = $1 AND employee_id IN (SELECT id FROM employees WHERE name IN ('Requester', 'Teammate'))",
    "UPDATE users SET employee_id = (SELECT id FROM employees WHERE org_id = $1 AND name = 'Teammate') WHERE org_id = $1 AND display_name = 'Requester'",
];

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_suggested_day_is_refused_when_it_is_sent_as_filing_it_would_be(owner: PgPool) {
    let w = world(owner).await;
    let monday = monday(&w).await;
    let day = |n| monday + Duration::days(n);
    let taken = w.file(day(3), day(3)).await;
    let id = w.file(monday, day(1)).await;
    let lock = "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) \
        SELECT $1, 'payroll', max(end_date) + 7, max(end_date) + 7, 'Closed' FROM leave_requests";
    set(&w.owner, lock).await;
    let past = (date!(2026 - 07 - 06), date!(2026 - 07 - 07));
    for ((start, end), code) in [
        ((day(5), day(6)), "leave_no_scheduled_workdays"),
        ((monday, day(1)), "leave_other_days_same"),
        ((day(2), day(3)), "leave_overlapping_request"),
        ((day(9), day(10)), "leave_period_closed"),
        // What was shown for the day is not what is sent.
        ((day(7), day(7)), "leave_concurrent_modification"),
        (past, "leave_other_days_past"),
    ] {
        refused(
            w.ask(&w.lead, &id, &json!(1), Some((start, end))).await,
            code,
        );
        if !code.ends_with("modification") && !code.ends_with("past") {
            assert_eq!(w.last_day(&w.lead, &id, start).await, code);
        }
    }
    balance(&w.owner, "Requester", 1).await;
    refused(
        w.ask(&w.lead, &id, &json!(1), Some((day(7), day(8)))).await,
        "leave_balance_insufficient",
    );
    // Nothing of it reached the applicant, and the day without a suggestion is still free to ask.
    assert!(w.questions().await.is_empty());
    let (status, body) = w.ask(&w.lead, &id, &json!(1), None).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert_eq!(w.status(&taken).await, ("pending".into(), 0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn nobody_is_asked_once_the_leave_has_begun_or_where_nobody_could_answer(owner: PgPool) {
    let w = world(owner).await;
    let begun = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let monday = monday(&w).await;
    let ahead = w.file(monday, monday).await;
    assert_eq!(
        w.open(&w.lead, &begun).await["my_actions"]["ask_other_days"],
        false
    );
    refused(
        w.ask(&w.lead, &begun, &json!(1), None).await,
        "leave_other_days_first_day_passed",
    );
    set(
        &w.owner,
        "UPDATE users SET is_active = false WHERE org_id = $1 AND employee_id = \
        (SELECT id FROM employees WHERE org_id = $1 AND name = 'Requester')",
    )
    .await;
    assert_eq!(
        w.open(&w.lead, &ahead).await["my_actions"]["ask_other_days"],
        false
    );
    refused(
        w.ask(&w.lead, &ahead, &json!(1), None).await,
        "leave_other_days_nobody_to_answer",
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_account_linked_to_another_record_since_moves_nobody(owner: PgPool) {
    let w = world(owner).await;
    let monday = monday(&w).await;
    let next = (monday + Duration::days(1), monday + Duration::days(1));
    let id = w.file(monday, monday).await;
    w.ask(&w.lead, &id, &json!(1), Some(next)).await;
    for sql in RELINK {
        set(&w.owner, sql).await;
    }
    let (status, body) = w.move_to(&id, next, Uuid::new_v4()).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    assert_eq!(w.status(&id).await, ("pending".into(), 0));
    let filed: i64 = one(
        &w.owner,
        "SELECT count(*) FROM leave_requests WHERE org_id = $1",
    )
    .await;
    assert_eq!(filed, 1);
    // Only for the request of the first record: the one it is linked to now can file those days itself.
    w.file(next.0, next.1).await;
}

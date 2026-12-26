// SPDX-License-Identifier: LicenseRef-Proprietary
//! Filing leave in a month somebody closed: only the people that close is about are refused.
use crate::{closing::*, moved::TRANSFER, world::*};
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// What filing leave from `start` to `end` answers: nothing when it went through, else why not.
async fn refusal(w: &World, token: &str, start: &str, end: &str) -> Option<String> {
    let body = json!({ "idempotency_key": Uuid::new_v4(), "leave_type": "annual", "start_date": start, "end_date": end });
    let (status, answer) = w
        .call(token, "POST", "/api/v2/leave/requests", Some(body))
        .await;
    if status == StatusCode::CREATED {
        return None;
    }
    assert_eq!(status, StatusCode::CONFLICT, "{answer}");
    Some(code(&answer).to_owned())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_locked_pay_group_stops_only_the_days_it_pays(owner: PgPool) {
    let w = world(owner).await;
    let closed = Some("leave_period_closed".to_owned());
    pay(&w, "Monthly").await;
    set(&w.owner, LOCK_JULY).await;
    pay(&w, "Daily").await;
    place(&w, "Teammate", "Daily", "2026-01-01", None).await;
    place(&w, "TeamLead", "Monthly", "2026-01-01", None).await;
    place(&w, "Requester", "Monthly", "2026-01-01", Some("2026-07-15")).await;
    place(&w, "Requester", "Daily", "2026-07-15", None).await;

    for (who, token, start, end, answer) in [
        (
            "paid by the other group",
            &w.teammate,
            "2026-07-06",
            "2026-07-06",
            None,
        ),
        (
            "paid by the locked one",
            &w.lead,
            "2026-07-06",
            "2026-07-06",
            closed.clone(),
        ),
        (
            "before they moved",
            &w.requester,
            "2026-07-14",
            "2026-07-14",
            closed.clone(),
        ),
        (
            "across the move",
            &w.requester,
            "2026-07-14",
            "2026-07-15",
            closed.clone(),
        ),
        (
            "from the day they moved",
            &w.requester,
            "2026-07-15",
            "2026-07-15",
            None,
        ),
        ("a month later", &w.lead, "2026-08-03", "2026-08-03", None),
    ] {
        assert_eq!(refusal(&w, token, start, end).await, answer, "{who}");
    }

    // The month is opened again.
    set(&w.owner, "UPDATE period_locks SET unlocked_at = now(), unlock_reason = 'Late slip' WHERE org_id = $1").await;
    assert_eq!(refusal(&w, &w.lead, "2026-07-06", "2026-07-06").await, None);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_closed_workplace_stops_whoever_works_there_that_day(owner: PgPool) {
    let w = world(owner).await;
    let closed = Some("leave_period_closed".to_owned());
    set(&w.owner, "INSERT INTO attendance_month_closes (org_id, branch_id, month, checks, attested_by) \
         SELECT b.org_id, b.id, '2026-07-01', '{}', u.id FROM branches b JOIN users u ON u.org_id = b.org_id AND u.display_name = 'TeamLead' WHERE b.org_id = $1").await;
    assert_eq!(
        refusal(&w, &w.requester, "2026-07-06", "2026-07-06").await,
        closed
    );
    // Somebody who works at another workplace from 1 July is not in that close; their colleague is.
    for sql in TRANSFER {
        set(&w.owner, sql).await;
    }
    assert_eq!(
        refusal(&w, &w.requester, "2026-07-06", "2026-07-06").await,
        None
    );
    assert_eq!(
        refusal(&w, &w.teammate, "2026-07-06", "2026-07-06").await,
        closed
    );

    // Payroll of the whole company is opened again, and the attendance under it with it.
    set(&w.owner, "INSERT INTO period_locks (org_id, domain, period_start, period_end, reason) VALUES ($1, 'payroll', '2026-07-01', '2026-07-31', 'Closed')").await;
    assert_eq!(
        refusal(&w, &w.requester, "2026-07-08", "2026-07-08").await,
        closed
    );
    set(&w.owner, "UPDATE period_locks SET unlocked_at = now(), unlock_reason = 'Late slip' WHERE org_id = $1").await;
    assert_eq!(
        refusal(&w, &w.teammate, "2026-07-06", "2026-07-06").await,
        None
    );
}

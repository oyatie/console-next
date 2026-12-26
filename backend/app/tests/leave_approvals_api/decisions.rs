// SPDX-License-Identifier: LicenseRef-Proprietary
//! What each decision writes, and what it refuses.
use crate::world::*;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_request_is_decided_once_and_never_as_an_older_version(owner: PgPool) {
    let w = world(owner).await;
    let other = w.approver("second", &Scope::Tenant).await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let (first, second) = (w.open(&w.lead, &id).await, w.open(&other, &id).await);

    let (a, b) = tokio::join!(
        w.decide(&w.lead, &id, &first, "APPROVE", ""),
        w.decide(&other, &id, &second, "APPROVE", "")
    );
    let mut statuses = [a.0, b.0];
    statuses.sort();
    assert_eq!(
        statuses,
        [StatusCode::OK, StatusCode::CONFLICT],
        "{a:?} {b:?}"
    );
    let refused = if a.0 == StatusCode::CONFLICT {
        &a.1
    } else {
        &b.1
    };
    assert_eq!(code(refused), "approval_document_changed", "{refused}");
    assert_eq!(
        w.status(&id).await,
        ("approved".into(), 1),
        "the balance moves once"
    );
    // Both read who decided, and neither is asked again.
    for token in [&w.lead, &other] {
        let after = w.open(token, &id).await;
        assert_eq!(
            (&after["status"]["key"], &after["my_actions"]["kind"]),
            (&json!("APPROVED"), &json!("none"))
        );
        assert_ne!(after["route"][0]["assignee"], "");
    }

    // The balance changed under an open document: what was seen is no longer what is approved.
    let id = w
        .request(&w.requester, "2026-07-08", "2026-07-08", None)
        .await;
    let seen = w.open(&w.lead, &id).await;
    balance(&w.owner, "Requester", 4).await;
    let (status, body) = w.decide(&w.lead, &id, &seen, "APPROVE", "").await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "approval_document_changed")
    );
    assert_eq!(w.status(&id).await.0, "pending");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn what_cannot_be_approved_says_why_and_writes_nothing(owner: PgPool) {
    let w = world(owner).await;
    // Their own request, where somebody else decides: shown with the server's reason, never offered.
    w.approver("second", &Scope::Tenant).await;
    let own = w.request(&w.lead, "2026-07-13", "2026-07-13", None).await;
    assert!(w.pending(&w.lead).await.is_empty());
    let document = w.open(&w.lead, &own).await;
    assert_eq!(
        (&document["box"], &document["decision_refusal"]),
        (
            &json!("requested"),
            &json!("leave_decide_requester_forbidden")
        )
    );
    let (status, body) = w.decide(&w.lead, &own, &document, "APPROVE", "").await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "leave_decide_requester_forbidden")
    );
    assert_eq!(w.status(&own).await, ("pending".into(), 0));

    // More days than are left.
    let short = w
        .request(&w.requester, "2026-07-06", "2026-07-08", None)
        .await;
    balance(&w.owner, "Requester", 2).await;
    let document = w.open(&w.lead, &short).await;
    assert_eq!(
        (
            &document["decision_refusal"],
            &document["leave"]["remaining_after_units"]
        ),
        (&json!("leave_balance_insufficient"), &json!("-1.000000"))
    );
    let (status, body) = w.decide(&w.lead, &short, &document, "APPROVE", "").await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "leave_balance_insufficient")
    );
    assert_eq!(w.status(&short).await, ("pending".into(), 0));

    // Days inside a closed month, by the approval inbox and by the older decision route alike.
    let closed = w
        .request(&w.teammate, "2026-07-06", "2026-07-06", None)
        .await;
    set(&w.owner, "INSERT INTO attendance_month_closes (org_id, branch_id, month, checks, attested_by) \
        SELECT $1, b.id, '2026-07-01', '{}', u.id FROM branches b, users u WHERE b.org_id = $1 AND u.org_id = $1 AND u.display_name = 'TeamLead'").await;
    let document = w.open(&w.lead, &closed).await;
    assert_eq!(document["decision_refusal"], "leave_period_closed");
    let (status, body) = w.decide(&w.lead, &closed, &document, "APPROVE", "").await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "leave_period_closed")
    );
    let older = format!(
        "/api/v2/leave/requests/{}/decide",
        closed.trim_start_matches("leave:")
    );
    let (status, body) = w
        .call(
            &w.lead,
            "POST",
            &older,
            Some(json!({ "decision": "approve", "expected_version": 1 })),
        )
        .await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "leave_period_closed"),
        "{body}"
    );
    assert_eq!(w.status(&closed).await, ("pending".into(), 0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn another_time_is_asked_for_only_when_nobody_would_be_on_duty(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    // One colleague on duty is enough to keep the dates. Where nobody works any more, other dates
    // would change nothing.
    for (away, on_duty) in [
        ("SELECT $1::uuid", 3),
        (
            "UPDATE employees SET employment_status = 'ON_LEAVE' WHERE org_id = $1 AND name NOT IN ('Requester', 'Teammate')",
            1,
        ),
        (
            "UPDATE employees SET employment_status = 'ON_LEAVE' WHERE org_id = $1",
            0,
        ),
    ] {
        set(&w.owner, away).await;
        let staffed = w.open(&w.lead, &id).await;
        assert_eq!(
            staffed["my_actions"]["time_change"],
            json!({ "available": false, "on_duty": on_duty })
        );
        let (status, body) = w
            .decide(&w.lead, &id, &staffed, "TIME_CHANGE", "We are busy")
            .await;
        assert_eq!(
            (status, code(&body)),
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                "leave_decide.time_change_ineligible"
            ),
            "{body}"
        );
    }

    set(&w.owner, "UPDATE employees SET employment_status = 'ACTIVE' WHERE org_id = $1 AND name = 'Requester'").await;
    let alone = w.open(&w.lead, &id).await;
    assert_eq!(
        alone["my_actions"]["time_change"],
        json!({ "available": true, "on_duty": 0 })
    );
    let (status, body) = w.decide(&w.lead, &id, &alone, "TIME_CHANGE", " ").await;
    assert_eq!(
        (status, code(&body), &body["error"]["errors"][0]["field"]),
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            "leave_time_change_message_required",
            &json!("opinion")
        ),
        "{body}"
    );
    assert_eq!(w.status(&id).await, ("pending".into(), 0));
    let (status, receipt) = w
        .decide(
            &w.lead,
            &id,
            &alone,
            "TIME_CHANGE",
            "Would the next day do?",
        )
        .await;
    assert_eq!(
        (status, &receipt["decision"]),
        (StatusCode::OK, &json!("TIME_CHANGE")),
        "{receipt}"
    );
    assert_eq!(w.status(&id).await, ("time_change_consult".into(), 0));
    // The applicant reads the message on their own leave page and on the document.
    let mine = w.open(&w.requester, &id).await;
    assert_eq!(
        (&mine["status"]["key"], &mine["summary"]),
        (&json!("TIME_CHANGE"), &json!("Would the next day do?"))
    );
}

/// Having decided a request once shows it, not how its person and their team stand today.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_past_approver_reads_the_request_and_nothing_of_today(owner: PgPool) {
    let w = world(owner).await;
    let past = w.approver("past", &Scope::Tenant).await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let seen = w.open(&past, &id).await;
    let (status, receipt) = w.decide(&past, &id, &seen, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "{receipt}");
    w.request(&w.teammate, "2026-07-06", "2026-07-06", None)
        .await;
    set(
        &w.owner,
        "UPDATE access_grants SET valid_to = now() WHERE org_id = $1",
    )
    .await;

    let completed = "/api/v1/approvals?box=completed&source=leave";
    let (_, page) = w.call(&past, "GET", completed, None).await;
    let document = w.open(&past, &id).await;
    for leave in [&page["items"][0]["leave"], &document["leave"]] {
        assert_eq!(leave["charge_units"], "1.000000", "{leave}");
        for today in ["remaining_units", "unit", "unit_headcount", "others_away"] {
            assert_eq!(leave[today], Value::Null, "{today}");
        }
    }
    assert_eq!(document["leave"]["days"][0]["others_away"], Value::Null);
    // Whoever still decides there, and the applicant, read on as before.
    for token in [&w.lead, &w.requester] {
        let leave = &w.open(token, &id).await["leave"];
        assert_eq!(
            (&leave["remaining_units"], &leave["days"][0]["others_away"]),
            (&json!("14.000000"), &json!(1))
        );
    }
}

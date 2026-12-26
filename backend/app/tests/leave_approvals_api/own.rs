// SPDX-License-Identifier: LicenseRef-Proprietary
//! What becomes of a request its approver cannot settle: the applicant takes it back, and more days
//! than are left are rejected or returned.
use crate::{support::role_pool, world::*};
use http::StatusCode;
use serde_json::json;
use sqlx::PgPool;

fn withdraw(id: &str) -> String {
    format!(
        "/api/v2/leave/requests/{}/withdraw",
        id.trim_start_matches("leave:")
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_applicant_takes_back_only_their_own_undecided_request(owner: PgPool) {
    let w = world(owner).await;
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    for other in [&w.teammate, &w.lead] {
        let (status, _) = w.call(other, "POST", &withdraw(&id), None).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
    }
    // Twice changes nothing more.
    for _ in 0..2 {
        let (status, body) = w.call(&w.requester, "POST", &withdraw(&id), None).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }
    assert_eq!(w.status(&id).await, ("withdrawn".into(), 0));
    assert!(w.pending(&w.lead).await.is_empty());
    let (_, mine) = w.call(&w.requester, "GET", "/api/v2/me/leave", None).await;
    assert!(
        !mine.to_string().contains(id.trim_start_matches("leave:")),
        "{mine}"
    );
    let read = w.open(&w.requester, &id).await;
    assert_eq!(
        (&read["status"]["key"], &read["my_actions"]["kind"]),
        (&json!("CANCELLED"), &json!("none"))
    );
    assert_eq!(read["route"][0]["state"], "waiting", "nobody decided it");

    // The command takes back only a request of the tenant its caller is in.
    let request = uuid::Uuid::parse_str(id.trim_start_matches("leave:")).unwrap();
    let requester: uuid::Uuid =
        sqlx::query_scalar("SELECT requester_user_id FROM leave_requests WHERE id = $1")
            .bind(request)
            .fetch_one(&w.owner)
            .await
            .unwrap();
    let command = role_pool(&w.owner, "console_leave_cmd").await;
    let refused = sqlx::query(
        "SELECT leave_api.withdraw_request($1, $2, $3, repeat('a', 32), repeat('b', 16))",
    )
    .bind(console_kernel_core::OrgId::one().as_uuid())
    .bind(request)
    .bind(requester)
    .execute(&command)
    .await
    .unwrap_err();
    assert!(
        refused.to_string().contains("leave_withdraw.not_found"),
        "{refused}"
    );

    // The dates are free again, and once decided the request stays.
    let again = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let seen = w.open(&w.lead, &again).await;
    let (status, body) = w.decide(&w.lead, &again, &seen, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    let (status, body) = w.call(&w.requester, "POST", &withdraw(&again), None).await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "leave_withdraw_already_decided"),
        "{body}"
    );
    assert_eq!(w.status(&again).await, ("approved".into(), 1));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn more_days_than_are_left_are_rejected_or_returned_and_never_approved(owner: PgPool) {
    let w = world(owner).await;
    for (decision, status) in [("REJECT", "rejected"), ("RETURN", "returned")] {
        let id = w
            .request(&w.requester, "2026-07-06", "2026-07-08", None)
            .await;
        // The leave a person has is not refused.
        let enough = w.open(&w.lead, &id).await;
        assert!(enough["my_actions"]["send_back"].is_null(), "{enough}");
        let (answer, body) = w.decide(&w.lead, &id, &enough, decision, "").await;
        assert_eq!(
            (answer, code(&body)),
            (StatusCode::CONFLICT, "approval_decision_unavailable"),
            "{decision}: {body}"
        );

        balance(&w.owner, "Requester", 2).await;
        let short = w.open(&w.lead, &id).await;
        assert_eq!(
            (
                &short["decision_refusal"],
                &short["my_actions"]["send_back"]
            ),
            (
                &json!("leave_balance_insufficient"),
                &json!({ "reject": true })
            )
        );
        let (answer, body) = w.decide(&w.lead, &id, &short, "APPROVE", "").await;
        assert_eq!(
            (answer, code(&body)),
            (StatusCode::CONFLICT, "leave_balance_insufficient")
        );
        let (answer, receipt) = w
            .decide(&w.lead, &id, &short, decision, "Two days are left")
            .await;
        assert_eq!(answer, StatusCode::OK, "{decision}: {receipt}");
        assert_eq!(w.status(&id).await, (status.into(), 0));
        let mine = w.open(&w.requester, &id).await;
        assert_eq!(mine["summary"], "Two days are left");
        balance(&w.owner, "Requester", 15).await;
    }

    // Asking for another time has its own ground, which the balance does not touch.
    let id = w
        .request(&w.requester, "2026-07-06", "2026-07-08", None)
        .await;
    balance(&w.owner, "Requester", 2).await;
    set(&w.owner, "UPDATE employees SET employment_status = 'ON_LEAVE' WHERE org_id = $1 AND name <> 'Requester'").await;
    let seen = w.open(&w.lead, &id).await;
    let (answer, body) = w
        .decide(&w.lead, &id, &seen, "TIME_CHANGE", "A later week?")
        .await;
    assert_eq!(answer, StatusCode::OK, "{body}");
}

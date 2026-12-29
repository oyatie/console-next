// SPDX-License-Identifier: LicenseRef-Proprietary
//! Whoever approves a closing approves what becomes of the access as they read it. A choice
//! made meanwhile makes another version of the change, whichever way the approval is sent.
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;

use super::access_moves::{Manager, closing, held, state, submit};
use super::fixture::{CHANGES, code, day, seed};
use super::harness::{Caller, released};
use super::late::{approver, routed};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_choice_made_since_the_approver_read_is_not_approved_unseen(pool: PgPool) {
    let t = routed(pool).await;
    let bulk = format!(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) \
         VALUES ('{}', 'approval.bulk.org_structure', 'true', '{}', 'policy_update')",
        t.org, t.actor
    );
    seed(&t.owner, t.org, bulk).await;
    let mut manager = Manager::drafter(&t).await;
    let (team, _, grant) = held(&t, t.sites[0]).await;
    let id = closing(&t, team, &day(3)).await;
    let (status, sent) = submit(&t, &id).await;
    assert_eq!(status, StatusCode::OK, "{sent}");
    let approver = Caller {
        service: released(&t.owner, &t.keys, "approvals,approvals-return-bulk-print").await,
        token: approver(&t).await.token,
    };
    let change = format!("{CHANGES}/{id}");
    let document = format!("/api/v1/approvals/org_change:{id}");
    let read = async || {
        let detail = approver.send("GET", &change, None, false).await.1;
        let document = approver.send("GET", &document, None, false).await.1;
        (detail, document)
    };
    let on_change = async |by: &Caller, step: usize, read: &Value| {
        let step = sent["approvalSteps"][step]["id"].as_str().unwrap();
        let body = json!({"decision": "APPROVED", "expected_version": read["version"]});
        let path = format!("{change}/approval-steps/{step}/decision");
        by.send("POST", &path, Some(body), false).await
    };
    let together = async |document: &Value| {
        let item =
            json!({"id": document["id"], "revision": document["revision"], "decision": "APPROVE"});
        let path = "/api/v1/approvals/bulk-decision";
        let body = json!({"items": [item]});
        let (status, body) = approver.send("POST", path, Some(body), false).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body["results"][0].clone()
    };

    let (detail, seen) = read().await;
    assert_eq!(seen["access_moves"][0]["state"], "UNDECIDED", "{seen}");
    let there = Some(("WORKPLACE", t.workplaces[0]));
    let (status, kept) = manager.choose(&t, &id, grant, there).await;
    assert_eq!((status, state(&kept)), (StatusCode::OK, "MOVES"), "{kept}");

    let (status, refused) = on_change(&approver, 0, &detail).await;
    let stale = (StatusCode::CONFLICT, "lifecycle.refuse.stale_version");
    assert_eq!((status, code(&refused)), stale, "{refused}");
    let body =
        json!({"decision": "APPROVE", "seen_fingerprint": seen["fingerprint"], "opinion": ""});
    let path = format!("{document}/decision");
    let (status, refused) = approver.send("POST", &path, Some(body), false).await;
    let stale = (StatusCode::CONFLICT, "approval_document_changed");
    assert_eq!((status, code(&refused)), stale, "{refused}");
    let refused = together(&seen).await;
    assert_eq!(
        (&refused["status"], &refused["error_code"]),
        (&json!("REFUSED"), &json!("approval_document_changed")),
        "{refused}"
    );
    let first = async || t.request(&id).await["approvalSteps"][0]["decision"].clone();
    assert_eq!(first().await, "PENDING");
    let waiting = "/api/v1/approvals?box=pending";
    let (_, waiting) = approver.send("GET", waiting, None, false).await;
    assert_eq!(waiting["items"][0]["id"], seen["id"], "{waiting}");

    // What it is now goes through; a choice that is refused makes nothing new of it.
    let (detail, seen) = read().await;
    assert_eq!(seen["access_moves"][0]["state"], "MOVES", "{seen}");
    assert_eq!(detail["events"][2]["action"], "access.choose", "{detail}");
    let (status, body) = manager.choose(&t, &id, grant, there).await;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let (again, same) = read().await;
    assert_eq!(
        (&again["version"], &same["revision"]),
        (&detail["version"], &seen["revision"])
    );
    let decided = together(&seen).await;
    assert_eq!(decided["status"], "DECIDED", "{decided}");
    assert_eq!(first().await, "APPROVED");
    // The page reads the choices apart from the change, and decides with the version they name.
    let next = super::late::approver(&t).await;
    let path = format!("{change}/access-moves");
    let (_, choices) = next.send("GET", &path, None, false).await;
    assert_eq!(state(&choices), "MOVES", "{choices}");
    let (status, body) = on_change(&next, 1, &choices).await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

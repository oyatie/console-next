// SPDX-License-Identifier: LicenseRef-Proprietary
//! What people find of a leave request in their To-dos, tab by tab.
use crate::other_days::monday;
use crate::world::*;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Duration;

const INBOX: &str = "/api/v1/me/action-inbox";

impl World {
    async fn to_dos(&self, token: &str, query: &str) -> Value {
        let (status, page) = self
            .call(token, "GET", &format!("{INBOX}{query}"), None)
            .await;
        assert_eq!(status, StatusCode::OK, "{query}: {page}");
        page
    }

    /// The ids of a tab, whose own count says the same.
    async fn tab(&self, token: &str, tab: &str) -> Vec<String> {
        let page = self.to_dos(token, &format!("?filter={tab}")).await;
        let ids = ids(&page);
        assert_eq!(page["counts"][tab]["total"], ids.len(), "{tab}: {page}");
        ids
    }

    async fn activity(&self, token: &str, id: &str) -> Vec<(String, String)> {
        let page = self.to_dos(token, &format!("/items/{id}/activity")).await;
        let text = |row: &Value, field: &str| row[field].as_str().unwrap().to_owned();
        let rows = page["items"].as_array().unwrap().iter();
        rows.map(|row| (text(row, "verb"), text(row, "actor_name")))
            .collect()
    }
}

fn ids(page: &Value) -> Vec<String> {
    let items = page["items"].as_array().unwrap().iter();
    items
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_undecided_request_waits_among_what_its_applicant_asked_for(owner: PgPool) {
    let w = world(owner).await;
    let monday = monday(&w).await;
    let id = w.file(monday, monday).await;
    let request = id.trim_start_matches("leave:");
    let waiting = format!("leave_waiting:{request}");
    let question = format!("leave_other_days:{request}");
    let none = Vec::<String>::new();
    assert_eq!(
        w.tab(&w.requester, "waiting").await,
        std::slice::from_ref(&waiting)
    );
    assert_eq!(w.tab(&w.requester, "turn").await, none);
    // The count stands beside the other tab as well.
    let turn = w.to_dos(&w.requester, "?filter=turn").await;
    assert_eq!(turn["counts"]["waiting"]["total"], 1, "{turn}");
    // It is the approver's turn, and nobody else's business.
    assert_eq!(w.tab(&w.lead, "turn").await, std::slice::from_ref(&id));
    assert_eq!(w.tab(&w.lead, "waiting").await, none);
    assert_eq!(w.tab(&w.teammate, "waiting").await, none);

    // Asked about its days it still waits for a decision, and the question is the applicant's turn.
    w.ask(&w.lead, &id, &json!(1), None).await;
    assert_eq!(
        w.tab(&w.requester, "waiting").await,
        std::slice::from_ref(&waiting)
    );
    assert_eq!(
        w.tab(&w.requester, "turn").await,
        std::slice::from_ref(&question)
    );
    let told = [("ask_other_days", "TeamLead"), ("submit", "Requester")]
        .map(|(verb, name)| (verb.to_owned(), name.to_owned()));
    assert_eq!(w.activity(&w.requester, &question).await, told);
    assert_eq!(w.activity(&w.requester, &waiting).await, told);
    assert_eq!(w.activity(&w.lead, &id).await, told);
    let uri = format!("{INBOX}/items/{waiting}/activity");
    let (status, _) = w.call(&w.teammate, "GET", &uri, None).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // Each is found page by page.
    let first = w.to_dos(&w.requester, "?limit=1").await;
    let cursor = first["next_cursor"].as_str().unwrap();
    let second = w
        .to_dos(&w.requester, &format!("?limit=1&cursor={cursor}"))
        .await;
    let mut met = [ids(&first), ids(&second)].concat();
    met.sort();
    assert_eq!(met, [question.clone(), waiting.clone()]);

    // A question put off leaves the tab; the request it is about does not.
    let until = &first["snooze_presets"][0]["date"];
    let uri = format!("{INBOX}/items/{question}/snooze");
    let (status, body) = w
        .call(&w.requester, "POST", &uri, Some(json!({ "until": until })))
        .await;
    assert!(status.is_success(), "{status} {body}");
    assert_eq!(w.tab(&w.requester, "turn").await, none);
    assert_eq!(
        w.tab(&w.requester, "waiting").await,
        std::slice::from_ref(&waiting)
    );

    w.keep(&id).await;
    let kept = w.activity(&w.requester, &waiting).await;
    assert_eq!(kept[0], ("keep_days".to_owned(), "Requester".to_owned()));
    let seen = w.open(&w.lead, &id).await;
    let (status, body) = w.decide(&w.lead, &id, &seen, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert_eq!(w.tab(&w.requester, "waiting").await, none);
}

/// Leave is due on its first day, so the views that go by the due day find it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn leave_that_has_begun_is_found_among_what_is_overdue(owner: PgPool) {
    let w = world(owner).await;
    let begun = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let later = monday(&w).await + Duration::days(1);
    w.file(later, later).await;
    for view in ["?attention=overdue", "?filter=deadlines"] {
        let page = w.to_dos(&w.lead, view).await;
        assert_eq!(ids(&page), std::slice::from_ref(&begun), "{view}: {page}");
    }
    // Its applicant owes nothing.
    let late = w.to_dos(&w.requester, "?attention=overdue").await;
    assert_eq!(ids(&late), Vec::<String>::new(), "{late}");
}

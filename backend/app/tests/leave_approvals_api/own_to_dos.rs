// SPDX-License-Identifier: LicenseRef-Proprietary
//! What people find of a leave request in their To-dos, tab by tab.
use crate::other_days::monday;
use crate::world::*;
use console_kernel_core::OrgId;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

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

    /// What the approver has to do, what waits for others, and how many approvals their menu counts.
    async fn approver_sees(&self) -> (Vec<String>, Vec<String>, u64) {
        let page = self.to_dos(&self.lead, "?filter=turn").await;
        let attention = page["attention_filters"].as_array().unwrap();
        let approvals = attention.iter().find(|a| a["key"] == "approvals");
        let turn = self.tab(&self.lead, "turn").await;
        let waiting = self.tab(&self.lead, "waiting").await;
        (turn, waiting, approvals.unwrap()["total"].as_u64().unwrap())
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

/// A request is its approver's turn, its applicant's while they are asked for another day, and the approver's
/// again with the answer or when none may come in time. The approver finds it and may decide throughout.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_request_is_its_applicants_turn_while_they_are_asked(owner: PgPool) {
    let w = world(owner).await;
    let monday = monday(&w).await;
    let turn = |id: &str| (vec![id.to_owned()], vec![], 1);
    let waits = |id: &str| (vec![], vec![id.to_owned()], 0);
    let nothing = (vec![], vec![], 0);
    let approve = async |id: &str| {
        let seen = w.open(&w.lead, id).await;
        let (status, body) = w.decide(&w.lead, id, &seen, "APPROVE", "").await;
        assert_eq!(status, StatusCode::OK, "{body}");
    };

    let kept = w.file(monday, monday).await;
    assert_eq!(w.approver_sees().await, turn(&kept));
    let own = w.to_dos(&w.lead, "?filter=turn").await;
    assert_eq!(own["items"][0]["who"], Value::Null, "{own}");
    w.ask(&w.lead, &kept, &json!(1), None).await;
    assert_eq!(w.approver_sees().await, waits(&kept));
    let asked = w.to_dos(&w.lead, "?filter=waiting").await;
    let item = &asked["items"][0];
    assert_eq!(
        (&item["kind"], &item["who"], &item["links"][0]["id"]),
        (
            &json!("leave_answer_waiting"),
            &json!("Requester"),
            &json!(kept)
        ),
        "{asked}"
    );
    // Whoever has to decide reads what was asked and by whom, as in the document. Both come from the same
    // `candidates`, the list only with more conditions: nobody finds the request here who may not open it.
    let document = w.open(&w.lead, &kept).await;
    let question = &document["leave"]["other_days"];
    assert_eq!(question["asked_by"], "TeamLead", "{document}");
    assert_eq!(&item["context"]["leave"]["other_days"], question);
    w.keep(&kept).await;
    assert_eq!(w.approver_sees().await, turn(&kept));
    approve(&kept).await;
    assert_eq!(w.approver_sees().await, nothing);

    // Moved, it is a new request; taken back, it is nobody's.
    let day = |n| monday + Duration::days(n);
    let old = w.file(day(1), day(1)).await;
    w.ask(&w.lead, &old, &json!(1), None).await;
    let (status, new) = w.move_to(&old, (day(2), day(2)), Uuid::new_v4()).await;
    assert_eq!(status, StatusCode::CREATED, "{new}");
    let new = format!("leave:{}", new["id"].as_str().unwrap());
    assert_eq!(w.approver_sees().await, turn(&new));
    w.ask(&w.lead, &new, &json!(1), None).await;
    assert_eq!(w.approver_sees().await, waits(&new));
    let request = new.trim_start_matches("leave:");
    let withdraw = format!("/api/v2/leave/requests/{request}/withdraw");
    let (status, body) = w.call(&w.requester, "POST", &withdraw, None).await;
    assert!(status.is_success(), "{body}");
    assert_eq!(w.approver_sees().await, nothing);

    // The approver need not wait for the answer.
    let decided = w.file(day(3), day(3)).await;
    w.ask(&w.lead, &decided, &json!(1), None).await;
    approve(&decided).await;
    assert_eq!(w.approver_sees().await, nothing);

    // Nobody answers from an account that is closed.
    let last = w.file(day(7), day(7)).await;
    w.ask(&w.lead, &last, &json!(1), None).await;
    assert_eq!(w.approver_sees().await, waits(&last));
    let active = async |on: bool| {
        let sql = "UPDATE users SET is_active = $2 WHERE org_id = $1 AND employee_id = \
            (SELECT id FROM employees WHERE org_id = $1 AND name = 'Requester')";
        sqlx::query(sql)
            .bind(OrgId::one().as_uuid())
            .bind(on)
            .execute(&w.owner)
            .await
            .unwrap();
    };
    active(false).await;
    assert_eq!(w.approver_sees().await, turn(&last));
    active(true).await;
    assert_eq!(w.approver_sees().await, waits(&last));

    // Nor in time, once today is the last working day before the leave: every weekday between is a holiday.
    sqlx::query(
        "INSERT INTO attendance_public_holidays (holiday_date, name, kind, substitute_for, basis, edition) \
         SELECT day::date, 'Closed', 'NATIONAL', NULL, 'LAW', extract(year FROM day)::text \
           FROM generate_series((now() AT TIME ZONE 'Asia/Seoul')::date + 1, $1 - 1, INTERVAL '1 day') day \
          WHERE extract(isodow FROM day) < 6 ON CONFLICT DO NOTHING",
    )
    .bind(day(7))
    .execute(&w.owner)
    .await
    .unwrap();
    assert_eq!(w.approver_sees().await, turn(&last));
    // The question itself still stands, and an answer still counts.
    assert_eq!(w.questions().await.len(), 1);
    assert_eq!(w.keep(&last).await.0, StatusCode::NO_CONTENT);
    assert_eq!(w.approver_sees().await, turn(&last));
}

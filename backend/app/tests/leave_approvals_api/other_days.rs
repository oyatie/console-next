// SPDX-License-Identifier: LicenseRef-Proprietary
//! Another day for leave that waits: the approver's one question and the applicant's two answers.
use crate::world::*;
use console_kernel_core::{Date, OrgId};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

type Answer = (StatusCode, Value);

/// A Monday at least two weeks ahead with no public holiday in three weeks, whatever day the test runs on.
pub(crate) async fn monday(w: &World) -> Date {
    set(&w.owner, "INSERT INTO attendance_public_holidays (holiday_date, name, kind, substitute_for, basis, edition) \
        SELECT make_date(year, 1, 1), 'New year', 'NATIONAL', NULL, 'LAW', year::text \
          FROM generate_series(extract(year FROM now())::int, extract(year FROM now())::int + 2) year \
         WHERE $1::uuid IS NOT NULL ON CONFLICT DO NOTHING").await;
    one(
        &w.owner,
        "SELECT day::date FROM generate_series(now() + interval '14 days', now() + interval '400 days', '1 day') day \
          WHERE $1::uuid IS NOT NULL AND extract(isodow FROM day) = 1 AND NOT EXISTS ( \
            SELECT 1 FROM attendance_public_holidays h \
             WHERE h.holiday_date BETWEEN day::date AND day::date + 20) LIMIT 1",
    )
    .await
}

fn uri(id: &str, last: &str) -> String {
    format!(
        "/api/v2/leave/requests/{}/{last}",
        id.trim_start_matches("leave:")
    )
}

impl World {
    pub(crate) async fn ask(
        &self,
        token: &str,
        id: &str,
        version: &Value,
        days: Option<(Date, Date)>,
    ) -> Answer {
        let mut body =
            json!({ "expected_version": version, "message": "The line is short that day" });
        if let Some((start, end)) = days {
            body["start_date"] = json!(start.to_string());
            body["end_date"] = json!(end.to_string());
        }
        self.call(token, "POST", &uri(id, "other-days"), Some(body))
            .await
    }

    pub(crate) async fn keep(&self, id: &str) -> Answer {
        self.call(&self.requester, "POST", &uri(id, "keep-days"), None)
            .await
    }

    pub(crate) async fn move_to(&self, id: &str, (start, end): (Date, Date), key: Uuid) -> Answer {
        let body = json!({ "idempotency_key": key, "start_date": start.to_string(), "end_date": end.to_string() });
        self.call(&self.requester, "POST", &uri(id, "move"), Some(body))
            .await
    }

    /// The last day the leave would have if it began on `start`, or why not.
    pub(crate) async fn last_day(&self, token: &str, id: &str, start: Date) -> String {
        let uri = uri(id, &format!("other-days?start_date={start}"));
        let (_, body) = self.call(token, "GET", &uri, None).await;
        body["end_date"]
            .as_str()
            .unwrap_or_else(|| code(&body))
            .to_owned()
    }

    /// What the applicant is asked in their To-dos.
    pub(crate) async fn questions(&self) -> Vec<Value> {
        let (status, page) = self
            .call(&self.requester, "GET", "/api/v1/me/action-inbox", None)
            .await;
        assert_eq!(status, StatusCode::OK, "{page}");
        let items = page["items"].as_array().unwrap().iter();
        // The request itself stands among them too, waiting for others.
        items
            .filter(|i| i["kind"] != "leave_waiting")
            .cloned()
            .collect()
    }

    pub(crate) async fn file(&self, start: Date, end: Date) -> String {
        self.request(&self.requester, &start.to_string(), &end.to_string(), None)
            .await
    }
}

pub(crate) fn refused((status, body): Answer, with: &str) {
    assert!(status.is_client_error(), "{with}: {status} {body}");
    assert_eq!(code(&body), with, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_approver_asks_once_and_the_request_keeps_waiting(owner: PgPool) {
    let w = world(owner).await;
    let monday = monday(&w).await;
    let wednesday = monday + Duration::days(2);
    let id = w.file(monday, monday).await;
    let first = w.open(&w.lead, &id).await;
    assert_eq!(first["my_actions"]["ask_other_days"], true, "{first}");

    // Neither the applicant nor somebody who decides nothing asks.
    for token in [&w.requester, &w.teammate] {
        let (status, body) = w.ask(token, &id, &json!(1), None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
    }
    assert!(w.questions().await.is_empty());
    assert_eq!(
        w.last_day(&w.lead, &id, wednesday).await,
        wednesday.to_string()
    );
    let (status, body) = w
        .ask(
            &w.lead,
            &id,
            &first["revision"],
            Some((wednesday, wednesday)),
        )
        .await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");

    // It waits on as it was, and says what was asked, to whoever decides and to the applicant.
    assert_eq!(w.status(&id).await, ("pending".into(), 0));
    let asked = json!({ "asked_by": "TeamLead", "start_date": wednesday.to_string(), "end_date": wednesday.to_string(),
                        "message": "The line is short that day", "kept": false });
    let seen = w.open(&w.lead, &id).await;
    assert_eq!(seen["my_actions"]["ask_other_days"], false, "{seen}");
    assert_eq!(seen["leave"]["other_days"], asked);
    assert_eq!(w.listed(&w.lead).await["leave"]["other_days"], asked);
    let (_, mine) = w.call(&w.requester, "GET", "/api/v2/me/leave", None).await;
    assert_eq!(mine["requests"]["items"][0]["other_days"], asked, "{mine}");
    let questions = w.questions().await;
    let [question] = questions.as_slice() else {
        panic!("{questions:?}")
    };
    assert_eq!(question["kind"], "leave_other_days");
    assert_eq!(question["links"][0]["kind"], "my_leave");
    assert_eq!(question["context"]["leave"]["other_days"], asked);
    assert!(
        question["due"].as_str().unwrap() > format!("{monday}").as_str(),
        "the end of the first day: {question}"
    );

    // Once: by the document as it was, and by the one that shows the question.
    refused(
        w.ask(&w.lead, &id, &first["revision"], None).await,
        "leave_concurrent_modification",
    );
    refused(
        w.ask(&w.lead, &id, &seen["revision"], None).await,
        "leave_other_days_already_asked",
    );

    // The question decides nothing: the request is approved as before, and that ends it.
    let (status, body) = w.decide(&w.lead, &id, &first, "APPROVE", "").await;
    assert_eq!(
        (status, code(&body)),
        (StatusCode::CONFLICT, "approval_document_changed")
    );
    let (status, body) = w.decide(&w.lead, &id, &seen, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
    assert!(w.questions().await.is_empty());
    refused(w.keep(&id).await, "leave_other_days_ended");
    refused(
        w.move_to(&id, (wednesday, wednesday), Uuid::new_v4()).await,
        "leave_other_days_ended",
    );
    assert_eq!(w.status(&id).await, ("approved".into(), 1));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_applicant_who_keeps_their_days_is_not_asked_again(owner: PgPool) {
    let w = world(owner).await;
    let monday = monday(&w).await;
    let id = w.file(monday, monday).await;
    refused(w.keep(&id).await, "leave_other_days_ended");
    w.ask(&w.lead, &id, &json!(1), None).await;
    let (status, body) = w.keep(&id).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert!(w.questions().await.is_empty());
    let seen = w.open(&w.lead, &id).await;
    assert_eq!(seen["leave"]["other_days"]["kept"], true, "{seen}");
    assert_eq!(seen["my_actions"]["ask_other_days"], false);
    refused(
        w.ask(&w.lead, &id, &seen["revision"], None).await,
        "leave_other_days_already_asked",
    );
    refused(w.keep(&id).await, "leave_other_days_ended");
    assert_eq!(w.pending(&w.lead).await, std::slice::from_ref(&id));
    let (status, body) = w.decide(&w.lead, &id, &seen, "APPROVE", "").await;
    assert_eq!(status, StatusCode::OK, "{body}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn moving_takes_the_request_back_and_files_the_same_workdays(owner: PgPool) {
    let w = world(owner).await;
    let monday = monday(&w).await;
    let day = |n| monday + Duration::days(n);
    // Thursday to Monday is three workdays, and so is Friday to Tuesday.
    let id = w.file(day(3), day(7)).await;
    let taken = w.file(day(16), day(16)).await;
    w.ask(&w.lead, &id, &json!(1), Some((day(4), day(8)))).await;
    assert_eq!(
        w.last_day(&w.requester, &id, day(4)).await,
        day(8).to_string()
    );
    assert_eq!(
        w.last_day(&w.requester, &id, monday).await,
        day(2).to_string()
    );

    // A day that cannot be filed leaves the request and its question as they were.
    let key = Uuid::new_v4();
    for (days, code) in [
        ((day(5), day(9)), "leave_no_scheduled_workdays"),
        ((day(14), day(16)), "leave_overlapping_request"),
        ((day(3), day(7)), "leave_other_days_same"),
    ] {
        refused(w.move_to(&id, days, key).await, code);
        assert_eq!(w.status(&id).await, ("pending".into(), 0), "{code}");
        assert_eq!(w.questions().await.len(), 1, "{code}");
    }

    let (status, new) = w.move_to(&id, (day(4), day(8)), key).await;
    assert_eq!(status, StatusCode::CREATED, "{new}");
    let new = format!("leave:{}", new["id"].as_str().unwrap());
    let (_, again) = w.move_to(&id, (day(4), day(8)), key).await;
    assert_eq!(format!("leave:{}", again["id"].as_str().unwrap()), new);
    assert_eq!(w.status(&id).await, ("withdrawn".into(), 0));
    assert_eq!(w.status(&new).await, ("pending".into(), 0));
    assert!(w.questions().await.is_empty());
    assert_eq!(w.pending(&w.lead).await, [new.clone(), taken]);

    // Each names the other, and the new one may be asked about in its turn.
    let days = |from: Date, to: Date| json!({ "start_date": from.to_string(), "end_date": to.to_string() });
    let filed = w.open(&w.lead, &new).await;
    let mut from = days(day(3), day(7));
    from["asked_by"] = json!("TeamLead");
    assert_eq!(filed["leave"]["moved_from"], from, "{filed}");
    assert_eq!(filed["leave"]["charge_units"], "3.000000");
    assert_eq!(filed["my_actions"]["ask_other_days"], true);
    let old = w.open(&w.requester, &id).await;
    let mut to = days(day(4), day(8));
    to["id"] = json!(new);
    assert_eq!(old["leave"]["moved_to"], to, "{old}");
    let written: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM audit_events WHERE org_id = $1 AND target_id = $2 ORDER BY occurred_at, action",
    )
    .bind(OrgId::one().as_uuid())
    .bind(id.trim_start_matches("leave:"))
    .fetch_all(&w.owner)
    .await
    .unwrap();
    assert_eq!(
        written,
        [
            "leave_request.create",
            "leave_request.other_days_ask",
            "leave_request.move",
            "leave_request.withdraw"
        ]
    );

    // A morning stays a morning.
    let half = w
        .request(
            &w.requester,
            &day(9).to_string(),
            &day(9).to_string(),
            Some("am"),
        )
        .await;
    w.ask(&w.lead, &half, &json!(1), None).await;
    let (status, moved) = w.move_to(&half, (day(10), day(10)), Uuid::new_v4()).await;
    assert_eq!(status, StatusCode::CREATED, "{moved}");
    assert_eq!(
        (
            &moved["leave_type"],
            &moved["partial_day_period"],
            &moved["charge_units"]
        ),
        (&json!("half_day"), &json!("am"), &json!("0.500000"))
    );
}

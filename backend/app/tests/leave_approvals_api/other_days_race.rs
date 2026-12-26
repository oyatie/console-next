// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two answers about one leave request at the same moment: one holds, the other is told, and nothing is
//! lost or filed twice.
use crate::{other_days::monday, world::*};
use console_kernel_core::OrgId;
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

type Answer = (StatusCode, Value);

/// Both answers at once: neither gets past the person and the request until both wait for them.
async fn at_once(
    w: &World,
    a: impl Future<Output = Answer>,
    b: impl Future<Output = Answer>,
) -> (Answer, Answer) {
    let mut held = w.owner.begin().await.unwrap();
    for sql in [
        "SELECT 1 FROM employees WHERE org_id = $1 FOR UPDATE",
        "SELECT 1 FROM leave_requests WHERE org_id = $1 FOR UPDATE",
    ] {
        sqlx::query(sql)
            .bind(OrgId::one().as_uuid())
            .execute(&mut *held)
            .await
            .unwrap();
    }
    let release = async {
        let both = async {
            while sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM pg_stat_activity \
                  WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(&w.owner)
            .await
            .unwrap()
                < 2
            {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(30), both)
            .await
            .expect("both never waited");
        held.commit().await.unwrap();
    };
    let (a, b, ()) = tokio::join!(a, b, release);
    (a, b)
}

fn won((status, _): &Answer) -> bool {
    status.is_success()
}

async fn left(w: &World) -> i64 {
    one(
        &w.owner,
        "SELECT leave_remaining::bigint FROM employees WHERE org_id = $1 AND name = 'Requester'",
    )
    .await
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn approving_and_moving_at_once_end_in_one_of_them(owner: PgPool) {
    let w = world(owner).await;
    let monday = monday(&w).await;
    for (round, approve_first) in [true, false, true, false].into_iter().enumerate() {
        let before = left(&w).await;
        let start = monday + Duration::days(i64::try_from(round).unwrap());
        let later = start + Duration::days(7);
        let id = w
            .request(&w.requester, &start.to_string(), &start.to_string(), None)
            .await;
        w.ask(&w.lead, &id, &json!(1), None).await;
        let seen = w.open(&w.lead, &id).await;
        let approve = w.decide(&w.lead, &id, &seen, "APPROVE", "");
        let moving = w.move_to(&id, (later, later), Uuid::new_v4());
        let (approved, moved) = if approve_first {
            at_once(&w, approve, moving).await
        } else {
            let (moved, approved) = at_once(&w, moving, approve).await;
            (approved, moved)
        };
        assert_ne!(won(&approved), won(&moved), "{approved:?} {moved:?}");
        if won(&approved) {
            assert_eq!(code(&moved.1), "leave_other_days_ended");
            assert_eq!(w.status(&id).await.0, "approved");
            assert_eq!(left(&w).await, before - 1);
            assert!(
                w.pending(&w.lead).await.is_empty(),
                "nothing is filed beside it"
            );
        } else {
            assert_eq!(code(&approved.1), "approval_document_changed");
            assert_eq!(w.status(&id).await.0, "withdrawn");
            assert_eq!(left(&w).await, before);
            // The one new request waits; it is approved so that the next round starts clear.
            let pending = w.pending(&w.lead).await;
            let [new] = pending.as_slice() else {
                panic!("{pending:?}")
            };
            let seen = w.open(&w.lead, new).await;
            let (status, body) = w.decide(&w.lead, new, &seen, "APPROVE", "").await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn approving_and_keeping_at_once_lose_neither(owner: PgPool) {
    let w = world(owner).await;
    let monday = monday(&w).await;
    for (round, approve_first) in [true, false, true, false].into_iter().enumerate() {
        let day = (monday + Duration::days(i64::try_from(round).unwrap())).to_string();
        let before = left(&w).await;
        let id = w.request(&w.requester, &day, &day, None).await;
        w.ask(&w.lead, &id, &json!(1), None).await;
        let seen = w.open(&w.lead, &id).await;
        let approve = w.decide(&w.lead, &id, &seen, "APPROVE", "");
        let (approved, kept) = if approve_first {
            at_once(&w, approve, w.keep(&id)).await
        } else {
            let (kept, approved) = at_once(&w, w.keep(&id), approve).await;
            (approved, kept)
        };
        assert_ne!(won(&approved), won(&kept), "{approved:?} {kept:?}");
        if won(&approved) {
            assert_eq!(code(&kept.1), "leave_other_days_ended");
        } else {
            // Told that the document changed, the approver reads the answer and decides.
            assert_eq!(code(&approved.1), "approval_document_changed");
            let seen = w.open(&w.lead, &id).await;
            assert_eq!(seen["leave"]["other_days"]["kept"], true);
            let (status, body) = w.decide(&w.lead, &id, &seen, "APPROVE", "").await;
            assert_eq!(status, StatusCode::OK, "{body}");
        }
        assert_eq!(w.status(&id).await.0, "approved");
        assert_eq!(left(&w).await, before - 1);
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn of_two_approvers_asking_at_once_one_asks(owner: PgPool) {
    let w = world(owner).await;
    let monday = monday(&w).await;
    let other = w.approver("other", &Scope::Tenant).await;
    let id = w
        .request(&w.requester, &monday.to_string(), &monday.to_string(), None)
        .await;
    let day = |n| (monday + Duration::days(n), monday + Duration::days(n));
    let version = json!(1);
    let (lead, second) = at_once(
        &w,
        w.ask(&w.lead, &id, &version, Some(day(1))),
        w.ask(&other, &id, &version, Some(day(2))),
    )
    .await;
    assert_ne!(won(&lead), won(&second), "{lead:?} {second:?}");
    let (winner, loser, day) = if won(&lead) {
        ("TeamLead", second, day(1))
    } else {
        ("other", lead, day(2))
    };
    assert_eq!(code(&loser.1), "leave_concurrent_modification");
    let asked = w.open(&w.lead, &id).await["leave"]["other_days"].clone();
    assert_eq!(
        (&asked["asked_by"], &asked["start_date"]),
        (&json!(winner), &json!(day.0.to_string()))
    );
}

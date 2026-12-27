// SPDX-License-Identifier: LicenseRef-Proprietary
//! People whose rows a closing of their workplace, or another change of them, has for longer than a request may
//! wait: whoever needs one of them for leave is told so and may try again, and nothing of theirs is saved.
use crate::alone::{account, approve_alone};
use crate::{other_days::monday, step_up::Keys, support::role_pool, world::*};
use console_kernel_core::OrgId;
use serde_json::json;
use sqlx::PgPool;
use time::Duration;
use uuid::Uuid;

/// Everything that takes the person's row first, one after the other: an approval alone, in a list and of
/// one's own leave, the applicant's move to other days, and a request.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_in_progress_is_named_and_nothing_is_saved(owner: PgPool) {
    let mut w = world(owner).await;
    // A limit for a lock, so that the wait for the person ends as one.
    let limited = w.owner.connect_options().as_ref().clone();
    let limited = PgPool::connect_lazy_with(limited.options([("lock_timeout", "1s")]));
    w.app = router(
        role_pool(&limited, "console_rt").await,
        role_pool(&limited, "console_leave_cmd").await,
        &w.keys,
        RELEASED,
    );
    let monday = monday(&w).await;
    let day = |n| (monday + Duration::days(n), monday + Duration::days(n));
    let file = async |token: &str, n| {
        let day = day(n).0.to_string();
        w.request(token, &day, &day, None).await
    };
    let alone = file(&w.requester, 0).await;
    let listed = file(&w.requester, 1).await;
    let moved = file(&w.requester, 2).await;
    let own = file(&w.lead, 0).await;
    w.ask(&w.lead, &moved, &json!(1), None).await;
    let seen = w.open(&w.lead, &alone).await;
    let offered = w.open(&w.lead, &own).await;
    let lead = (w.lead.as_str(), account(&w, "TeamLead").await);
    let new = json!({ "idempotency_key": Uuid::new_v4(), "leave_type": "annual",
        "start_date": day(7).0.to_string(), "end_date": day(7).0.to_string() });
    let key = Uuid::new_v4();
    let mut keys = Keys::new();
    let mut all = async || {
        let filed = w.call(
            &w.requester,
            "POST",
            "/api/v2/leave/requests",
            Some(new.clone()),
        );
        let answers = [
            w.decide(&w.lead, &alone, &seen, "APPROVE", "").await,
            approve_alone(&w, lead, &mut keys, &own, &offered, true).await,
            w.move_to(&moved, day(8), key).await,
            filed.await,
        ];
        let shown = [(listed.as_str(), 1, "1.000000")];
        (answers, w.bulk(&w.lead, &shown).await)
    };

    let mut held = w.owner.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM employees WHERE org_id = $1 FOR NO KEY UPDATE")
        .bind(OrgId::one().as_uuid())
        .execute(held.as_mut())
        .await
        .unwrap();
    let (answers, in_a_list) = all().await;
    let answers = answers.map(|(status, body)| (status.as_u16(), code(&body).to_owned()));
    let busy = [503; 4].map(|status| (status, "period_busy".to_owned()));
    assert_eq!((answers, in_a_list), (busy, vec!["period_busy".to_owned()]));
    for id in [&alone, &listed, &moved, &own] {
        assert_eq!(w.status(id).await, ("pending".into(), 0));
    }
    let requests = "SELECT count(*) FROM leave_requests WHERE org_id = $1";
    assert_eq!(one::<i64>(&w.owner, requests).await, 4);

    // The very same requests once more, now that nobody holds the people.
    held.rollback().await.unwrap();
    let (answers, in_a_list) = all().await;
    for (status, body) in answers {
        assert!(status.is_success(), "{body}");
    }
    assert_eq!(in_a_list, ["APPROVED"]);
}

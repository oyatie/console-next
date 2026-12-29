// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two departments that close at the same moment, each with somebody who manages access:
//! neither may count the other's as the one who remains.
use console_app::org_change_schedule::apply_due_org_changes;
use http::StatusCode;
use sqlx::PgPool;
use time::Duration;

use super::access_moves::{closing, holds, places, submit};
use super::fixture::{day, tenant, today};
use super::late::refusals;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn of_two_closings_at_once_the_second_sees_what_the_first_left(pool: PgPool) {
    let t = tenant(pool).await;
    let (mut accounts, mut ids) = (Vec::new(), Vec::new());
    for name in ["First", "Second"] {
        let team = t.dept(name, t.sites[0]).await;
        accounts.push(holds(&t, team, ("access", &["view", "edit"])).await.0);
        ids.push(closing(&t, team, &day(3)).await);
    }
    for id in &ids {
        let (status, sent) = submit(&t, id).await;
        assert_eq!(status, StatusCode::OK, "{sent}");
    }

    // Both closings are under way before either ends anybody's access.
    let mut hold = t.owner.begin().await.unwrap();
    sqlx::query("SELECT id FROM users WHERE id = ANY($1) FOR UPDATE")
        .bind(&accounts)
        .execute(hold.as_mut())
        .await
        .unwrap();
    let on = today() + Duration::days(3);
    let run = || {
        let owner = t.owner.clone();
        tokio::spawn(async move { apply_due_org_changes(&owner, on).await })
    };
    let (first, second) = (run(), run());
    let waits = async {
        loop {
            let waiting: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM pg_stat_activity WHERE datname = current_database() AND wait_event_type = 'Lock'",
            )
            .fetch_one(&t.owner)
            .await
            .unwrap();
            if waiting == 2 {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(30), waits)
        .await
        .unwrap();
    hold.rollback().await.unwrap();
    let applied = first.await.unwrap().unwrap() + second.await.unwrap().unwrap();
    assert_eq!(applied, 1);

    let mut left = 0;
    for account in accounts {
        left += places(&t, account).await.len();
    }
    assert_eq!(left, 1, "somebody still manages access");
    let mut refused = Vec::new();
    for id in &ids {
        let change = t.request(id).await;
        refused.extend(refusals(&change).into_iter().map(String::from));
    }
    assert_eq!(refused, ["LAST_ACCESS_MANAGER"]);
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two tabs restoring at once present the same fresh token: the reuse grace
//! hands the one that waited the other's successor.

use super::*;

#[sqlx::test(migrator = "MIGRATOR")]
async fn a_refresh_waiting_on_the_account_lock_shares_the_first_ones_successor(owner: PgPool) {
    let user = user(&owner).await;
    let one = runtime(&owner, "grace-first-tab").await;
    let two = runtime(&owner, "grace-second-tab").await;
    let issued = issue(&one, user).await;
    let token = issued.token.as_str().to_owned();
    // Both requests queue on the Account lock (users FOR NO KEY UPDATE), the first
    // lock a rotation takes, so they overlap whatever the scheduler does.
    let (held, pid) = account(&owner, user).await;
    let presented = token.clone();
    let first = tokio::spawn(async move { rotate(&one, &presented).await });
    let first_pid = blocked(&owner, "grace-first-tab", pid).await;
    let second = tokio::spawn(async move { rotate(&two, &token).await });
    blocked(&owner, "grace-second-tab", first_pid).await;
    held.rollback().await.unwrap();
    let first = timeout(WAIT, first).await.unwrap().unwrap().unwrap();
    let second = timeout(WAIT, second).await.unwrap().unwrap().unwrap();
    assert_eq!(
        (first.token_id, first.token.as_str()),
        (second.token_id, second.token.as_str())
    );
    let state: (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM auth_refresh_tokens WHERE family_id = $1), \
                count(*) FILTER (WHERE action = 'auth.refresh'), \
                count(*) FILTER (WHERE action = 'auth.refresh.grace_replay') \
           FROM audit_events WHERE target_id = $1::text",
    )
    .bind(issued.family_id)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(state, (2, 1, 1));
}

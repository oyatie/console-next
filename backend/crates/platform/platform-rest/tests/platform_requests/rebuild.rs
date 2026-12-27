// SPDX-License-Identifier: LicenseRef-Proprietary
//! The worklist through a rollout. A writer from the release that shipped
//! platform_request_events alone still writes and reads on today's schema, and the pending
//! rebuild gives exactly the rows the current writer keeps, numbered oldest wait first.
use super::*;

const EVENTS: i64 = 20261221160000000;
const REBUILD: &str =
    include_str!("../../../db/pending/20261221200000000_platform_request_waiting.contract.sql");
/// The request writer and reader of the release before the worklist, verbatim.
const PREVIOUS_INSERT: &str = "INSERT INTO platform_request_events
         (org_id,id,request_id,revision,requester_id,actor_id,vendor,category,action,message)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT DO NOTHING";
const PREVIOUS_LIST: &str = "SELECT jsonb_build_object('id',e.id,'request_id',e.request_id,'revision',e.revision,
          'category',e.category,'action',e.action,'vendor',e.vendor,'message',e.message,'created_at',e.created_at)
         FROM platform_request_events e
         WHERE e.org_id=$1 AND ($2::uuid IS NULL OR e.requester_id=$2)
           AND CASE WHEN $3::uuid IS NOT NULL THEN e.request_id=$3 ELSE NOT EXISTS (
             SELECT 1 FROM platform_request_events n WHERE n.org_id=e.org_id
               AND n.request_id=e.request_id AND n.revision>e.revision) END
           AND ($4::uuid IS NULL OR (e.created_at,e.id)<(
             SELECT c.created_at,c.id FROM platform_request_events c WHERE c.org_id=$1 AND c.id=$4
               AND ($2 IS NULL OR c.requester_id=$2) AND ($3 IS NULL OR c.request_id=$3)))
         ORDER BY e.created_at DESC,e.id DESC LIMIT 26";

async fn requester(h: &Support) -> Uuid {
    sqlx::query_scalar("SELECT id FROM users WHERE org_id=$1 AND display_name='Tenant reader'")
        .bind(h.org)
        .fetch_one(&h.owner)
        .await
        .unwrap()
}

/// The previous writer, as the runtime role under the customer's own boundary.
async fn previous(h: &Support, request: Uuid, revision: i32, vendor: bool, action: &str) {
    let asker = requester(h).await;
    let mut tx = h.rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(h.org.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let id = if revision == 1 {
        request
    } else {
        Uuid::new_v4()
    };
    let actor = if vendor { *h.a.id.as_uuid() } else { asker };
    let written = sqlx::query(PREVIOUS_INSERT)
        .bind(h.org)
        .bind(id)
        .bind(request)
        .bind(revision)
        .bind(asker)
        .bind(actor)
        .bind(vendor)
        .bind("SUPPORT")
        .bind(action)
        .bind("A customer question")
        .execute(tx.as_mut())
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(written, 1);
    let listed: Vec<Value> = sqlx::query_scalar(PREVIOUS_LIST)
        .bind(h.org)
        .bind(asker)
        .bind(request)
        .bind(None::<Uuid>)
        .fetch_all(tx.as_mut())
        .await
        .unwrap();
    assert_eq!(listed.len(), usize::try_from(revision).unwrap());
    tx.commit().await.unwrap();
}

/// A question from before the worklist existed, in SQL: today's server needs today's schema.
async fn asked_before(owner: &PgPool) -> (Uuid, Uuid) {
    let (org, asker, request) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    sqlx::query("INSERT INTO organizations(id,slug,name) VALUES($1,'before-worklist','Before')")
        .bind(org)
        .execute(owner)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users(id,org_id,display_name,roles) VALUES($1,$2,'Asker',ARRAY[]::text[])",
    )
    .bind(asker)
    .bind(org)
    .execute(owner)
    .await
    .unwrap();
    sqlx::query(PREVIOUS_INSERT)
        .bind(org)
        .bind(request)
        .bind(request)
        .bind(1)
        .bind(asker)
        .bind(asker)
        .bind(false)
        .bind("SUPPORT")
        .bind("OPEN")
        .bind("A customer question")
        .execute(owner)
        .await
        .unwrap();
    (org, request)
}

async fn created(owner: &PgPool, request: Uuid, revision: i32) -> time::OffsetDateTime {
    sqlx::query_scalar(
        "SELECT created_at FROM platform_request_events WHERE request_id=$1 AND revision=$2",
    )
    .bind(request)
    .bind(revision)
    .fetch_one(owner)
    .await
    .unwrap()
}

type Row = (Uuid, Uuid, time::OffsetDateTime);
async fn worklist(owner: &PgPool) -> Vec<Row> {
    sqlx::query_as("SELECT customer_id, request_id, waiting_since FROM platform_request_waiting ORDER BY position")
        .fetch_all(owner)
        .await
        .unwrap()
}

fn support(request: Uuid, revision: i32, action: &str) -> Value {
    let mut body = message(request, revision, action);
    body["category"] = json!("SUPPORT");
    body
}

async fn rebuild(owner: &PgPool) {
    sqlx::raw_sql(REBUILD).execute(owner).await.unwrap();
}

#[sqlx::test(migrations = false)]
async fn a_previous_writer_keeps_working_and_the_rebuild_matches_the_current_writer(owner: PgPool) {
    let migrator = &console_platform_test_support::MIGRATOR;
    migrator.run_to(EVENTS, &owner).await.unwrap();
    let (before, asked) = asked_before(&owner).await;
    migrator.run(&owner).await.unwrap();
    let late = Support::new(owner.clone()).await;
    let early = Support::new(owner.clone()).await;
    // The customer listed later waited longer.
    let first = Uuid::new_v4();
    previous(&early, first, 1, false, "OPEN").await;
    let (answered, resolved, open) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    for (revision, vendor, action) in [
        (1, false, "OPEN"),
        (2, true, "REPLY"),
        (3, false, "REPLY"),
        (4, false, "REPLY"),
    ] {
        previous(&late, answered, revision, vendor, action).await;
    }
    previous(&late, resolved, 1, false, "OPEN").await;
    previous(&late, resolved, 2, true, "RESOLVE").await;
    previous(&late, open, 1, false, "OPEN").await;
    // The previous release on today's schema: its writes and reads are unchanged, and it
    // keeps no worklist row, which is what the pending rebuild is for.
    let during = Uuid::new_v4();
    previous(&late, during, 1, false, "OPEN").await;
    assert!(worklist(&owner).await.is_empty());
    rebuild(&owner).await;
    let expected = vec![
        (before, asked, created(&owner, asked, 1).await),
        (early.org, first, created(&owner, first, 1).await),
        (late.org, answered, created(&owner, answered, 3).await),
        (late.org, open, created(&owner, open, 1).await),
        (late.org, during, created(&owner, during, 1).await),
    ];
    assert_eq!(
        worklist(&owner).await,
        expected,
        "oldest wait first, across customers"
    );

    // The current writer keeps the rows itself; dropping them all and rebuilding agrees.
    let customer = format!("/api/platform/requests?org_id={}", late.org);
    assert_eq!(
        late.send("POST", &customer, support(open, 1, "REPLY"), &late.a.token)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        late.send("POST", MINE, support(resolved, 2, "REOPEN"), &late.reader)
            .await
            .0,
        StatusCode::OK
    );
    let fresh = Uuid::new_v4();
    assert_eq!(
        late.send("POST", MINE, message(fresh, 0, "OPEN"), &late.reader)
            .await
            .0,
        StatusCode::OK
    );
    let kept = worklist(&owner).await;
    assert_eq!(kept.len(), 6, "{kept:?}");
    sqlx::query("DELETE FROM platform_request_waiting")
        .execute(&owner)
        .await
        .unwrap();
    rebuild(&owner).await;
    let mut by_wait = kept.clone();
    by_wait.sort_by_key(|row| (row.2, row.0, row.1));
    assert_eq!(worklist(&owner).await, by_wait);
    rebuild(&owner).await;
    assert_eq!(worklist(&owner).await, by_wait, "the rebuild is idempotent");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_answer_during_the_rebuild_never_leaves_its_conversation_waiting(owner: PgPool) {
    let h = Support::new(owner.clone()).await;
    let asked = Uuid::new_v4();
    assert_eq!(
        h.send("POST", MINE, message(asked, 0, "OPEN"), &h.reader)
            .await
            .0,
        StatusCode::OK
    );
    // Staff answer, written and synced but not yet committed when the rebuild starts.
    let mut answer = h.rt.begin().await.unwrap();
    let reply = Uuid::new_v4();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(h.org.to_string())
        .execute(answer.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO platform_request_events
         (org_id,id,request_id,revision,requester_id,actor_id,vendor,category,action,message)
         SELECT $1,$2,$3,2,requester_id,$4,true,'FEATURE','REPLY','Here is how'
         FROM platform_request_events WHERE org_id=$1 AND id=$3",
    )
    .bind(h.org)
    .bind(reply)
    .bind(asked)
    .bind(h.a.id.as_uuid())
    .execute(answer.as_mut())
    .await
    .unwrap();
    sqlx::query("SELECT platform_request_waiting_sync($1,$2)")
        .bind(h.org)
        .bind(reply)
        .execute(answer.as_mut())
        .await
        .unwrap();
    let rebuilding = tokio::spawn({
        let owner = owner.clone();
        async move { rebuild(&owner).await }
    });
    // The rebuild waits for the answer rather than reading around it.
    let mut waiting = false;
    for _ in 0..200 {
        waiting = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM pg_stat_activity
             WHERE wait_event_type='Lock' AND query LIKE '%platform_request_waiting_rebuild%')",
        )
        .fetch_one(&owner)
        .await
        .unwrap();
        if waiting {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(waiting, "the rebuild never waited for the answer in flight");
    answer.commit().await.unwrap();
    rebuilding.await.unwrap();
    assert!(
        worklist(&owner).await.iter().all(|row| row.1 != asked),
        "an answered conversation is listed as waiting"
    );
}

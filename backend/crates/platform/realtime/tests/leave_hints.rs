// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who may read a leave request is worked out beside the listener that serves every company: a slow answer
//! holds up nothing else, and a hint outlives the connection that dropped while it was worked out.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[allow(dead_code)] // The other change-stream tests use the rest.
mod common;

use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{change, hello, next};
use console_kernel_core::{BranchScope, OrgId, TraceContext, UserId};
use console_messenger_adapter_postgres::PgMessengerStore;
use console_messenger_application::{CreateThreadCommand, SendMessageCommand};
use console_messenger_domain::ThreadKind;
use console_platform_authz::Principal;
use console_platform_realtime::{
    LeaveReaders, LeaveReadersFuture, PgRealtimeHub, PostgresMessageNotifier, RealtimeConnection,
    RealtimeEvent, StreamFrom,
};
use console_platform_test_support::{
    runtime_role_pool, seed_branch, seed_org_and_super_admin, seed_user,
};
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use tokio::sync::Semaphore;
use uuid::Uuid;

/// Every account may read every request, once it is let through.
struct Answers {
    let_through: Semaphore,
    asked: Mutex<Vec<(OrgId, Vec<Uuid>)>>,
}

impl Answers {
    const fn new() -> Self {
        Self {
            let_through: Semaphore::const_new(0),
            asked: Mutex::new(Vec::new()),
        }
    }

    fn answer<'a>(
        &'static self,
        org: OrgId,
        accounts: &'a [Uuid],
        requests: &'a [Uuid],
    ) -> LeaveReadersFuture<'a> {
        self.asked.lock().unwrap().push((org, requests.to_vec()));
        Box::pin(async move {
            self.let_through.acquire().await?.forget();
            let of = |account: &Uuid| {
                let account = *account;
                requests.iter().map(move |request| (account, *request))
            };
            Ok(accounts.iter().flat_map(of).collect())
        })
    }

    /// What was asked, once it is this many times.
    async fn asked(&self, times: usize) -> Vec<(OrgId, Vec<Uuid>)> {
        for _ in 0..500 {
            let asked = self.asked.lock().unwrap().clone();
            if asked.len() >= times {
                assert_eq!(asked.len(), times);
                return asked;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!(
            "asked {} times, not {times}",
            self.asked.lock().unwrap().len()
        );
    }
}

async fn hub(owner: &PgPool, readers: LeaveReaders) -> Arc<PgRealtimeHub> {
    let pool = runtime_role_pool(owner).await;
    Arc::new(PgRealtimeHub::new(pool, Default::default()).with_leave_readers(readers))
}

async fn open(
    hub: &Arc<PgRealtimeHub>,
    org: OrgId,
    user: UserId,
    cursor: Option<i64>,
) -> RealtimeConnection {
    let session = Principal::new(user, org, Default::default(), BranchScope::All);
    let from = StreamFrom {
        last_message_id: None,
        last_event_id: cursor,
    };
    hub.connect_stream(session, from).await
}

/// One transaction begun `ago` seconds before now that changed a leave request, or a row `user` always hears of.
async fn changed(
    owner: &PgPool,
    org: OrgId,
    ago: f64,
    request: Option<Uuid>,
    user: Option<UserId>,
) -> i64 {
    let rows = [
        request.map(|id| ("leave_request", id)),
        user.map(|user| ("workspace", *user.as_uuid())),
    ];
    let mut tx = owner.begin().await.unwrap();
    let mut last = 0;
    for (kind, id) in rows.into_iter().flatten() {
        last = sqlx::query_scalar(
            "INSERT INTO resource_changes (org_id, audit_event_id, resource_type, resource_id, created_at) \
             VALUES ($1, gen_random_uuid(), $2, $3, now() - make_interval(secs => $4)) RETURNING seq",
        )
        .bind(org.as_uuid())
        .bind(kind)
        .bind(id.to_string())
        .bind(ago)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    }
    sqlx::query("SELECT pg_notify('resource_changed', json_build_object('org', $1, 'tx', pg_current_xact_id()::text)::text)")
        .bind(org.as_uuid())
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    last
}

async fn frame(connection: &mut RealtimeConnection) -> (i64, String) {
    let (seq, kind, _) = change(&next(connection).await);
    (seq, kind)
}

fn hint(seq: i64) -> (i64, String) {
    (seq, "leave".into())
}

static SLOW: Answers = Answers::new();
fn slow<'a>(
    _: &'a mut Transaction<'_, Postgres>,
    org: OrgId,
    accounts: &'a [Uuid],
    requests: &'a [Uuid],
) -> LeaveReadersFuture<'a> {
    SLOW.answer(org, accounts, requests)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_slow_answer_holds_up_no_other_row_no_message_and_not_the_status_check(owner: PgPool) {
    let org = OrgId::one();
    let branch = seed_branch(&owner, "region", "branch").await;
    let sender = seed_user(&owner, "Sender", "ADMIN", branch).await;
    let reader = seed_user(&owner, "Reader", "ADMIN", branch).await;
    let hub = hub(&owner, slow).await;
    let _listener = hub.clone().start_postgres_listener().await.unwrap();
    let mut page = open(&hub, org, reader, None).await;
    hello(&mut page).await;

    let told = changed(&owner, org, 0.0, Some(Uuid::new_v4()), Some(reader)).await;
    assert_eq!(frame(&mut page).await, (told, "workspace".into()));
    SLOW.asked(1).await;
    let store = PgMessengerStore::new(owner.clone())
        .with_notifier(Arc::new(PostgresMessageNotifier::new(owner.clone())));
    let (trace, occurred_at) = (TraceContext::generate, OffsetDateTime::now_utc());
    console_platform_request_context::scope_org(org, async {
        let thread = CreateThreadCommand {
            actor: sender,
            branch_scope: BranchScope::single(branch),
            branch_id: branch,
            kind: ThreadKind::Team,
            visibility: None,
            title: Some("Line 2".into()),
            work_order_id: None,
            member_ids: vec![sender, reader],
            trace: trace(),
            occurred_at,
        };
        let message = SendMessageCommand {
            actor: sender,
            branch_scope: BranchScope::single(branch),
            thread_id: store.create_thread(thread).await.unwrap().id,
            body: "Hello".into(),
            attachment_evidence_ids: Vec::new(),
            quoted_message_id: None,
            trace: trace(),
            occurred_at,
        };
        store.send_message(message).await.unwrap();
    })
    .await;
    let message = next(&mut page).await;
    assert!(
        matches!(message, RealtimeEvent::MessagePosted { .. }),
        "{message:?}"
    );
    assert!(hub.status_heartbeat().await);

    SLOW.let_through.add_permits(1);
    assert_eq!(frame(&mut page).await, hint(told - 1));
}

static BUSY: Answers = Answers::new();
fn busy<'a>(
    _: &'a mut Transaction<'_, Postgres>,
    org: OrgId,
    accounts: &'a [Uuid],
    requests: &'a [Uuid],
) -> LeaveReadersFuture<'a> {
    BUSY.answer(org, accounts, requests)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_company_has_one_answer_at_a_time_and_all_companies_two(owner: PgPool) {
    let orgs = [OrgId::one(), OrgId::new(), OrgId::new()];
    let hub = hub(&owner, busy).await;
    let _listener = hub.clone().start_postgres_listener().await.unwrap();
    let user = seed_org_and_super_admin(&owner, *orgs[0].as_uuid(), "first").await;
    let mut page = open(&hub, orgs[0], user, None).await;
    hello(&mut page).await;

    let ids: [Uuid; 5] = std::array::from_fn(|_| Uuid::new_v4());
    let first = changed(&owner, orgs[0], 0.0, Some(ids[0]), None).await;
    BUSY.asked(1).await;
    changed(&owner, orgs[1], 0.0, Some(ids[1]), None).await;
    BUSY.asked(2).await;
    changed(&owner, orgs[2], 0.0, Some(ids[2]), None).await;
    let second = changed(&owner, orgs[0], 0.0, Some(ids[3]), None).await;
    let third = changed(&owner, orgs[0], 0.0, Some(ids[4]), Some(user)).await;
    assert_eq!(frame(&mut page).await, (third, "workspace".into()));
    BUSY.asked(2).await;

    // The third company has waited longest; the first one's later changes are asked about together.
    BUSY.let_through.add_permits(1);
    assert_eq!(frame(&mut page).await, hint(first));
    BUSY.asked(3).await;
    BUSY.let_through.add_permits(3);
    assert_eq!(frame(&mut page).await, hint(second));
    assert_eq!(frame(&mut page).await, hint(third - 1));
    let asked = [
        (orgs[0], vec![ids[0]]),
        (orgs[1], vec![ids[1]]),
        (orgs[2], vec![ids[2]]),
        (orgs[0], vec![ids[3], ids[4]]),
    ];
    assert_eq!(BUSY.asked(4).await, asked);
}

static LATE: Answers = Answers::new();
fn late<'a>(
    _: &'a mut Transaction<'_, Postgres>,
    org: OrgId,
    accounts: &'a [Uuid],
    requests: &'a [Uuid],
) -> LeaveReadersFuture<'a> {
    LATE.answer(org, accounts, requests)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_hint_still_worked_out_when_the_page_drops_is_told_once_when_it_is_back(owner: PgPool) {
    let org = OrgId::one();
    let user = seed_org_and_super_admin(&owner, *org.as_uuid(), "reader").await;
    let hub = hub(&owner, late).await;
    let _listener = hub.clone().start_postgres_listener().await.unwrap();
    let mut page = open(&hub, org, user, None).await;
    hello(&mut page).await;

    // As long in its transaction as one may be, and then still being worked out while the page moves on.
    let asked = changed(&owner, org, 50.0, Some(Uuid::new_v4()), None).await;
    LATE.asked(1).await;
    let seen = changed(&owner, org, 0.0, None, Some(user)).await;
    assert_eq!(frame(&mut page).await, (seen, "workspace".into()));
    hub.remove_connection(page.id()).await;

    let mut page = open(&hub, org, user, Some(seen)).await;
    LATE.asked(2).await;
    LATE.let_through.add_permits(2);
    assert_eq!(frame(&mut page).await, hint(asked));
    assert_eq!(frame(&mut page).await, (seen, "workspace".into()));
    hello(&mut page).await;
    // The next one goes out after the first was, so nothing between them means it was not told again.
    let later = changed(&owner, org, 0.0, Some(Uuid::new_v4()), None).await;
    LATE.let_through.add_permits(1);
    assert_eq!(frame(&mut page).await, hint(later));
}

static FAILS: Answers = Answers::new();
fn fails<'a>(
    _: &'a mut Transaction<'_, Postgres>,
    org: OrgId,
    accounts: &'a [Uuid],
    requests: &'a [Uuid],
) -> LeaveReadersFuture<'a> {
    let first = FAILS.asked.lock().unwrap().is_empty();
    FAILS.let_through.add_permits(1);
    let answer = FAILS.answer(org, accounts, requests);
    Box::pin(async move {
        if first {
            return Err("no answer".into());
        }
        answer.await
    })
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_answer_that_fails_does_not_silence_the_company(owner: PgPool) {
    let org = OrgId::one();
    let user = seed_org_and_super_admin(&owner, *org.as_uuid(), "reader").await;
    let hub = hub(&owner, fails).await;
    let _listener = hub.clone().start_postgres_listener().await.unwrap();
    let mut page = open(&hub, org, user, None).await;
    hello(&mut page).await;
    changed(&owner, org, 0.0, Some(Uuid::new_v4()), None).await;
    FAILS.asked(1).await;
    let told = changed(&owner, org, 0.0, Some(Uuid::new_v4()), None).await;
    assert_eq!(frame(&mut page).await, hint(told));
}

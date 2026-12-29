// SPDX-License-Identifier: LicenseRef-Proprietary
//! Answers about who may read a leave request that a test lets through, and the pages and changes around them.
use super::common::{change, next};
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::Principal;
use console_platform_realtime::{
    LeaveReaders, LeaveReadersFuture, PgRealtimeHub, RealtimeConnection, StreamFrom,
};
use console_platform_test_support::runtime_role_pool;
use sqlx::PgPool;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::Semaphore;
use uuid::Uuid;

/// Every account may read every request, once it is let through.
pub struct Answers {
    pub let_through: Semaphore,
    pub asked: Mutex<Vec<(OrgId, Vec<Uuid>)>>,
}

impl Answers {
    pub const fn new() -> Self {
        Self {
            let_through: Semaphore::const_new(0),
            asked: Mutex::new(Vec::new()),
        }
    }

    pub fn answer<'a>(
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
    pub async fn asked(&self, times: usize) -> Vec<(OrgId, Vec<Uuid>)> {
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

pub async fn hub(owner: &PgPool, readers: LeaveReaders) -> Arc<PgRealtimeHub> {
    let pool = runtime_role_pool(owner).await;
    Arc::new(PgRealtimeHub::new(pool, Default::default()).with_leave_readers(readers))
}

pub async fn open(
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
pub async fn changed(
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

pub async fn frame(connection: &mut RealtimeConnection) -> (i64, String) {
    let (seq, kind, _) = change(&next(connection).await);
    (seq, kind)
}

pub fn hint(seq: i64) -> (i64, String) {
    (seq, "leave".into())
}

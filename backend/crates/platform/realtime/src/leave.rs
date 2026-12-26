// SPDX-License-Identifier: LicenseRef-Proprietary
//! Leave on the change stream. Who may decide for a person follows from live grants and from where that
//! person works now, which no door reads from a row: the app says it when the row is delivered.

use std::collections::{BTreeSet, HashMap};
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use console_kernel_core::{OrgId, UserId};
use console_platform_db::with_org_conn;
use sqlx::{PgPool, Postgres, Transaction};
use tokio::sync::Semaphore;
use tokio::time::{Instant, timeout};
use uuid::Uuid;

use crate::filter::ChangeRow;
use crate::{PgRealtimeHub, RealtimeError};

pub type LeaveReadersFuture<'a> = Pin<
    Box<
        dyn Future<Output = Result<Vec<(Uuid, Uuid)>, Box<dyn std::error::Error + Send + Sync>>>
            + Send
            + 'a,
    >,
>;

/// Who among the accounts may read which of the requests now, as (account, request).
pub type LeaveReaders = for<'a> fn(
    &'a mut Transaction<'_, Postgres>,
    OrgId,
    &'a [Uuid],
    &'a [Uuid],
) -> LeaveReadersFuture<'a>;

/// The hint a request's readers get, each on the key of their own account.
pub(crate) const HINT: &str = "leave";

fn requests(rows: &[ChangeRow]) -> Vec<(Uuid, i64)> {
    rows.iter()
        .filter(|row| row.resource_type == "leave_request")
        .filter_map(|row| Some((row.resource_id.as_deref()?.parse().ok()?, row.seq)))
        .collect()
}

/// How long a hint may take, from the wake of its change until its readers hear of it.
///
/// It goes out within this time or not at all, and a resume looks this much further back: so one that was still
/// being worked out when a connection dropped is replayed, even past a cursor that had moved on. A round has half of it,
/// so what waited for a round that took too long still has a whole one of its own.
const HINT_TIME: Duration = Duration::from_secs(10);

/// How many companies' hints are worked out at once, each on a connection of the pool that serves the requests.
const PLACES: usize = 2;

/// One transaction's leave requests, by the `seq` of their change, whose readers are still to be told.
#[derive(Debug)]
struct Told {
    requests: Vec<(Uuid, i64)>,
    woken: Instant,
}

/// The hints being worked out, beside the listener that serves every company.
#[derive(Debug)]
pub(crate) struct LeaveHints {
    readers: Option<LeaveReaders>,
    /// By company, which has one task while it is in here; what arrives meanwhile is that task's next round.
    waiting: Mutex<HashMap<OrgId, Vec<Told>>>,
    places: Semaphore,
}

impl Default for LeaveHints {
    fn default() -> Self {
        Self {
            readers: None,
            waiting: Mutex::default(),
            places: Semaphore::new(PLACES),
        }
    }
}

impl LeaveHints {
    fn waiting(&self) -> MutexGuard<'_, HashMap<OrgId, Vec<Told>>> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The one task of a company in `waiting`, which its end takes out of there, even if it panics or is cancelled.
struct Company {
    hub: Arc<PgRealtimeHub>,
    org: OrgId,
    ended: bool,
}

impl Drop for Company {
    fn drop(&mut self) {
        if !self.ended {
            self.hub.leave.waiting().remove(&self.org);
        }
    }
}

/// One hint for each of `accounts` and each request that account may read.
async fn hints(
    readers: LeaveReaders,
    pool: &PgPool,
    org: OrgId,
    accounts: Vec<Uuid>,
    requests: Vec<(Uuid, i64)>,
) -> Result<Vec<ChangeRow>, RealtimeError> {
    let ids: Vec<Uuid> = requests.iter().map(|(id, _)| *id).collect();
    let found = with_org_conn(pool, org, move |tx| {
        Box::pin(async move {
            readers(tx, org, &accounts, &ids)
                .await
                .map_err(RealtimeError::LeaveReaders)
        })
    })
    .await?;
    let hint = |account: Uuid, seq: i64| ChangeRow {
        seq,
        resource_type: HINT.to_owned(),
        resource_id: Some(account.to_string()),
        branch_id: None,
        ver: None,
        bulk_job_act: None,
    };
    Ok(found
        .into_iter()
        .flat_map(|(account, request)| {
            let of = requests.iter().filter(move |(id, _)| *id == request);
            of.map(move |(_, seq)| hint(account, *seq))
        })
        .collect())
}

impl PgRealtimeHub {
    /// A hub without these tells nobody of leave.
    #[must_use]
    pub fn with_leave_readers(mut self, readers: LeaveReaders) -> Self {
        self.leave.readers = Some(readers);
        self
    }

    /// How much further back than its cursor a resume looks for the sake of [`HINT_TIME`].
    pub(crate) fn hint_time(&self) -> Duration {
        self.leave.readers.map_or(Duration::ZERO, |_| HINT_TIME)
    }

    /// A replay's `rows` with the hints for the one account that resumes.
    pub(crate) async fn with_leave_hints(
        &self,
        pool: &PgPool,
        org: OrgId,
        account: UserId,
        mut rows: Vec<ChangeRow>,
    ) -> Result<Vec<ChangeRow>, RealtimeError> {
        let requests = requests(&rows);
        if let Some(readers) = self.leave.readers.filter(|_| !requests.is_empty()) {
            rows.extend(hints(readers, pool, org, vec![*account.as_uuid()], requests).await?);
        }
        Ok(rows)
    }

    /// Has the leave readers of a woken transaction told, without keeping the listener.
    pub(crate) fn tell_of_leave(self: &Arc<Self>, org: OrgId, rows: &[ChangeRow]) {
        let (Some(readers), Some(pool)) = (self.leave.readers, self.pool.clone()) else {
            return;
        };
        let requests = requests(rows);
        if requests.is_empty() {
            return;
        }
        let told = Told {
            requests,
            woken: Instant::now(),
        };
        // Let go of before the task starts: at a shutdown it ends at once, and its end takes the same lock.
        let running = {
            let mut waiting = self.leave.waiting();
            let running = waiting.contains_key(&org);
            waiting.entry(org).or_default().push(told);
            running
        };
        if !running {
            let company = Company {
                hub: Arc::clone(self),
                org,
                ended: false,
            };
            tokio::spawn(company.tell(readers, pool));
        }
    }

    async fn accounts_of(&self, org: OrgId) -> Vec<Uuid> {
        let connections = self.connections.lock().await;
        let open = connections
            .values()
            .filter(|slot| slot.principal.org_id == org && slot.reader.is_some());
        let accounts: BTreeSet<Uuid> = open.map(|slot| *slot.principal.user_id.as_uuid()).collect();
        accounts.into_iter().collect()
    }
}

impl Company {
    async fn tell(mut self, readers: LeaveReaders, pool: PgPool) {
        while let Some(told) = self.next_told() {
            let (hub, org) = (&self.hub, self.org);
            let requests = told.iter().flat_map(|told| told.requests.clone()).collect();
            let work = async {
                let _place = hub.leave.places.acquire().await;
                let accounts = hub.accounts_of(org).await;
                hints(readers, &pool, org, accounts, requests).await
            };
            match timeout(HINT_TIME / 2, work)
                .await
                .unwrap_or(Err(RealtimeError::ReadTimedOut))
            {
                Ok(hints) => {
                    for Told { requests, woken } in told {
                        let of =
                            |hint: &&ChangeRow| requests.iter().any(|(_, seq)| *seq == hint.seq);
                        let hints: Vec<_> = hints.iter().filter(of).cloned().collect();
                        hub.dispatch_changes(org, &hints, woken).await;
                    }
                }
                Err(error) => {
                    tracing::warn!(%error, "nobody was told of a leave request's change");
                }
            }
        }
    }

    /// What arrived for the company since; without any, its task has ended.
    fn next_told(&mut self) -> Option<Vec<Told>> {
        let mut waiting = self.hub.leave.waiting();
        let told = waiting
            .get_mut(&self.org)
            .map(std::mem::take)
            .unwrap_or_default();
        if told.is_empty() {
            waiting.remove(&self.org);
            self.ended = true;
            return None;
        }
        Some(told)
    }
}

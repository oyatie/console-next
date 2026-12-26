// SPDX-License-Identifier: LicenseRef-Proprietary
//! Leave on the change stream. Who may decide for a person follows from live grants and from where that
//! person works now, which no door reads from a row: the app says it when the row is delivered.

use std::pin::Pin;

use console_kernel_core::{OrgId, UserId};
use console_platform_db::with_org_conn;
use sqlx::postgres::PgListener;
use sqlx::{Acquire, PgPool, Postgres, Transaction};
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

/// Adds one hint for each of `accounts` and each request in `rows` that account may read.
async fn add_hints(
    readers: LeaveReaders,
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    accounts: &[Uuid],
    rows: &mut Vec<ChangeRow>,
) -> Result<(), RealtimeError> {
    let requests = requests(rows);
    let ids: Vec<Uuid> = requests.iter().map(|(id, _)| *id).collect();
    for (account, request) in readers(tx, org, accounts, &ids)
        .await
        .map_err(RealtimeError::LeaveReaders)?
    {
        rows.extend(
            requests
                .iter()
                .filter(|(id, _)| *id == request)
                .map(|(_, seq)| ChangeRow {
                    seq: *seq,
                    resource_type: HINT.to_owned(),
                    resource_id: Some(account.to_string()),
                    branch_id: None,
                    ver: None,
                    bulk_job_act: None,
                }),
        );
    }
    Ok(())
}

impl PgRealtimeHub {
    /// A hub without these tells nobody of leave.
    #[must_use]
    pub fn with_leave_readers(mut self, readers: LeaveReaders) -> Self {
        self.leave_readers = Some(readers);
        self
    }

    /// A replay's `rows` with the hints for the one account that resumes.
    pub(crate) async fn with_leave_hints(
        &self,
        pool: &PgPool,
        org: OrgId,
        account: UserId,
        mut rows: Vec<ChangeRow>,
    ) -> Result<Vec<ChangeRow>, RealtimeError> {
        let Some(readers) = self.leave_readers.filter(|_| !requests(&rows).is_empty()) else {
            return Ok(rows);
        };
        with_org_conn(pool, org, move |tx| {
            Box::pin(async move {
                add_hints(readers, tx, org, &[*account.as_uuid()], &mut rows).await?;
                Ok(rows)
            })
        })
        .await
    }

    /// The hints for the accounts connected now, read on the listener's own connection like the rows.
    pub(crate) async fn add_live_leave_hints(
        &self,
        listener: &mut PgListener,
        org: OrgId,
        rows: &mut Vec<ChangeRow>,
    ) -> Result<(), RealtimeError> {
        let Some(readers) = self.leave_readers.filter(|_| !requests(rows).is_empty()) else {
            return Ok(());
        };
        let mut accounts: Vec<Uuid> = self
            .connections
            .lock()
            .await
            .values()
            .filter(|slot| slot.principal.org_id == org && slot.reader.is_some())
            .map(|slot| *slot.principal.user_id.as_uuid())
            .collect();
        accounts.sort_unstable();
        accounts.dedup();
        let mut tx = listener.begin().await?;
        add_hints(readers, &mut tx, org, &accounts, rows).await?;
        Ok(tx.commit().await?)
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which company's rows are emptied when: everyone once a Korean day, one batch each per tick, up to a
//! limit for all of them together.
use std::panic::AssertUnwindSafe;
use std::sync::Arc;

use console_kernel_core::OrgId;
use futures::FutureExt;
use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::{BATCH, empty_expired_rows};
use crate::{AuditChainError, SealSigner};

/// Rows a day, for all companies together, because each goes to the write-ahead log and from there to the
/// paid backup: at most 200 MB a day. Measured with the backup's compression: 0.4 KB for a row that stays on
/// its page, and 13 KB for one that loses a name in `after_snap`, which counts as ten.
/// shortcut: a restart begins the day's count anew; keep it in the database once restarts are frequent.
pub const ROWS_A_DAY: usize = 100_000;

/// Who still waits today, and how many rows may still be emptied.
#[derive(Default)]
pub(crate) struct Daily {
    listed: Option<Date>,
    waiting: Vec<Option<OrgId>>,
    left: usize,
}

impl Daily {
    pub(crate) async fn tick(&mut self, pool: &PgPool, signer: Option<&Arc<dyn SealSigner>>) {
        let today = (OffsetDateTime::now_utc() + Duration::hours(9)).date();
        let new_day = self.listed != Some(today);
        if new_day {
            if let Err(error) = console_platform_db::store_default_settings(pool).await {
                tracing::error!(%error, "default settings of the audit rows could not be stored");
            }
            match everyone(pool).await {
                Ok(all) => {
                    (self.waiting, self.listed, self.left) = (all, Some(today), ROWS_A_DAY);
                }
                Err(error) => {
                    tracing::error!(%error, "audit expiry: companies could not be listed");
                }
            }
        }
        let waited = !self.waiting.is_empty();
        empty_next(pool, signer, &mut self.waiting, &mut self.left).await;
        if new_day || (waited && self.waiting.is_empty()) {
            match overdue_days(pool).await {
                Ok(days) => {
                    metrics::gauge!("console_platform_audit_rows_overdue_days").set(f64::from(days))
                }
                Err(error) => tracing::error!(%error, "overdue audit rows could not be read"),
            }
        }
    }
}

/// For how many days the oldest row has been waiting: more than two say that the job fails or falls behind, and
/// are written down with the customer for our own pages.
///
/// # Errors
/// Database failure at any company, after all others: a number without it would look better than it is.
pub async fn overdue_days(pool: &PgPool) -> Result<i32, AuditChainError> {
    let (mut oldest, mut failed) = (0, None);
    for org in everyone(pool).await? {
        let days = sqlx::query_scalar::<_, i32>("SELECT audit_note_late($1, $2)")
            .bind(org.map(|org| *org.as_uuid()))
            .bind(ROWS_A_DAY as i32)
            // rls-arming: ok SECURITY DEFINER, one number of the company it is asked about
            .fetch_one(pool)
            .await;
        match days {
            Ok(days) => oldest = oldest.max(days),
            Err(error) => failed = Some(error),
        }
    }
    failed.map_or(Ok(oldest), |error| Err(error.into()))
}

/// Every company, and `None` for the rows that removed companies left: what a new day has to go through.
///
/// # Errors
/// Database failure.
pub async fn everyone(pool: &PgPool) -> Result<Vec<Option<OrgId>>, AuditChainError> {
    let orgs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM platform_list_organizations()")
        // rls-arming: ok id-only tenant discovery; every company's rows are emptied under its own scope
        .fetch_all(pool)
        .await?;
    let mut waiting: Vec<_> = orgs.into_iter().map(OrgId::from_uuid).map(Some).collect();
    waiting.push(None);
    Ok(waiting)
}

/// One batch for each company still waiting, as long as rows are left for today; who may have more stays in
/// the list for the next tick. One company's failure never stops the others, and its rows are tried again the
/// next day.
pub async fn empty_next(
    pool: &PgPool,
    signer: Option<&Arc<dyn SealSigner>>,
    waiting: &mut Vec<Option<OrgId>>,
    left: &mut usize,
) {
    for org in std::mem::take(waiting) {
        if *left == 0 {
            waiting.push(org);
            continue;
        }
        let emptied = AssertUnwindSafe(empty_one(pool, org, signer))
            .catch_unwind()
            .await;
        match emptied {
            Ok(Ok(0)) => {}
            Ok(Ok(counted)) => {
                tracing::info!(?org, counted, "audit rows past their retention emptied");
                *left = left.saturating_sub(counted);
                waiting.push(org);
            }
            Ok(Err(error)) => {
                tracing::error!(?org, %error, "audit rows past their retention could not be emptied");
            }
            Err(_) => tracing::error!(?org, "emptying audit rows past their retention panicked"),
        }
    }
}

async fn empty_one(
    pool: &PgPool,
    org: Option<OrgId>,
    signer: Option<&Arc<dyn SealSigner>>,
) -> Result<usize, AuditChainError> {
    let Some(org) = org else {
        let counted: i32 = sqlx::query_scalar("SELECT audit_empty_erased_rows($1)")
            .bind(BATCH)
            // rls-arming: ok SECURITY DEFINER over rows that belong to no company any more
            .fetch_one(pool)
            .await?;
        return Ok(counted as usize);
    };
    empty_expired_rows(pool, org, signer).await
}

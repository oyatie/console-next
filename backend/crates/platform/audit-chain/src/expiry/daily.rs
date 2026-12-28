// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which company's rows are emptied when: everyone once a Korean day, one batch each per tick.
use std::sync::Arc;

use console_kernel_core::OrgId;
use sqlx::PgPool;
use time::{Date, Duration, OffsetDateTime};
use uuid::Uuid;

use super::{BATCH, empty_expired_rows};
use crate::{AuditChainError, SealSigner};

/// Who still waits today.
#[derive(Default)]
pub(crate) struct Daily {
    listed: Option<Date>,
    waiting: Vec<Option<OrgId>>,
}

impl Daily {
    pub(crate) async fn tick(&mut self, pool: &PgPool, signer: Option<&Arc<dyn SealSigner>>) {
        let today = (OffsetDateTime::now_utc() + Duration::hours(9)).date();
        if self.listed != Some(today) {
            match everyone(pool).await {
                Ok(all) => (self.waiting, self.listed) = (all, Some(today)),
                Err(error) => {
                    tracing::error!(%error, "audit expiry: companies could not be listed");
                }
            }
        }
        empty_next(pool, signer, &mut self.waiting).await;
    }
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

/// One batch for each company still waiting; who has more stays in the list for the next tick. Each emptied
/// row is written anew to the log volume that every customer shares, so a large backlog takes its time. One
/// company's failure never stops the others, and its rows are tried again the next day.
pub async fn empty_next(
    pool: &PgPool,
    signer: Option<&Arc<dyn SealSigner>>,
    waiting: &mut Vec<Option<OrgId>>,
) {
    for org in std::mem::take(waiting) {
        let emptied = match org {
            Some(org) => empty_expired_rows(pool, org, signer).await,
            None => sqlx::query_scalar::<_, i64>("SELECT audit_empty_erased_rows($1)")
                .bind(BATCH)
                // rls-arming: ok SECURITY DEFINER over rows that belong to no company any more
                .fetch_one(pool)
                .await
                .map(|rows| (rows as usize, rows == i64::from(BATCH)))
                .map_err(Into::into),
        };
        match emptied {
            Ok((rows, more)) => {
                if rows > 0 {
                    tracing::info!(?org, rows, more, "audit rows past their retention emptied");
                }
                if more {
                    waiting.push(org);
                }
            }
            Err(error) => {
                tracing::error!(?org, %error, "audit rows past their retention could not be emptied");
            }
        }
    }
}

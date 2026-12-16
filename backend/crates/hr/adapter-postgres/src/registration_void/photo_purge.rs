// SPDX-License-Identifier: LicenseRef-Proprietary
//! The worker tick's photo purge: a destroyed person's photo objects (queued in
//! `employee_photo_purges` by the destroy, after its presign lifetime) are removed from object
//! storage, and each row goes once its object is gone. A purge of an object already gone succeeds,
//! so a second worker or a retry after a lost delete is harmless; a refusal is retried later.

use std::fmt::Display;
use std::future::Future;

use console_kernel_core::OrgId;
use console_platform_db::with_org_conn;
use uuid::Uuid;

use crate::{HrError, HrService};

/// At most this many objects per tenant per tick.
const BATCH: i64 = 100;

/// One pass: objects purged and objects left for a later attempt.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PhotoPurgeStats {
    pub purged: usize,
    pub retried: usize,
}

impl HrService {
    /// Purges every due photo object with `purge` (the object store's purge of a key in the
    /// photos' bucket). One tenant's fault is logged and retried next tick.
    ///
    /// # Errors
    /// Only the tenant listing itself.
    pub async fn drain_photo_purges<F, Fut, E>(&self, purge: F) -> Result<PhotoPurgeStats, HrError>
    where
        F: Fn(String) -> Fut,
        Fut: Future<Output = Result<(), E>>,
        E: Display,
    {
        let orgs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM platform_list_organizations()")
            // rls-arming: ok platform_list_organizations() is the SECURITY DEFINER id-only tenant discovery; every per-org statement below runs under with_org_conn
            .fetch_all(&self.pool)
            .await?;
        let mut stats = PhotoPurgeStats::default();
        for org in orgs {
            if let Err(error) = self
                .drain_photo_purges_in(OrgId::from_uuid(org), &purge, &mut stats)
                .await
            {
                tracing::warn!(%org, code = error.code, "photo purge failed; retrying next run");
            }
        }
        Ok(stats)
    }

    async fn drain_photo_purges_in<F, Fut, E>(
        &self,
        org: OrgId,
        purge: &F,
        stats: &mut PhotoPurgeStats,
    ) -> Result<(), HrError>
    where
        F: Fn(String) -> Fut,
        Fut: Future<Output = Result<(), E>>,
        E: Display,
    {
        let org_uuid = *org.as_uuid();
        let due: Vec<(Uuid, String, i32)> =
            with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
                Box::pin(async move {
                    Ok(sqlx::query_as(
                        "SELECT p.upload_id, u.object_key, p.attempts FROM employee_photo_purges p \
                       JOIN employee_photo_uploads u ON u.org_id = p.org_id AND u.id = p.upload_id \
                      WHERE p.org_id = $1 AND p.next_attempt_at <= clock_timestamp() \
                      ORDER BY p.next_attempt_at LIMIT $2",
                    )
                    .bind(org_uuid)
                    .bind(BATCH)
                    .fetch_all(tx.as_mut())
                    .await?)
                })
            })
            .await?;
        for (upload, key, attempts) in due {
            let failure = purge(key).await.err().map(|e| e.to_string());
            let retry = failure.is_some();
            with_org_conn::<_, _, HrError>(&self.pool, org, move |tx| {
                Box::pin(async move { settle(tx, upload, attempts, failure).await })
            })
            .await?;
            if retry {
                stats.retried += 1;
            } else {
                stats.purged += 1;
            }
        }
        Ok(())
    }
}

/// One purge's outcome on its queue row: gone once the object is, else tried again later (a
/// minute, doubling per failure, at most an hour). Queue bookkeeping, not a change to anyone's
/// record: the destroy that queued it audited the person.
async fn settle(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    upload: Uuid,
    attempts: i32,
    failure: Option<String>,
) -> Result<(), HrError> {
    match failure {
        None => {
            sqlx::query(
                "DELETE FROM employee_photo_purges \
                  WHERE org_id = NULLIF(current_setting('app.current_org', true), '')::uuid \
                    AND upload_id = $1",
            )
            .bind(upload)
            .execute(tx.as_mut())
            .await?
        }
        Some(error) => {
            sqlx::query(
                "UPDATE employee_photo_purges SET attempts = attempts + 1, \
                   next_attempt_at = clock_timestamp() + make_interval(secs => $2), \
                   last_error = left($3, 500) \
                 WHERE org_id = NULLIF(current_setting('app.current_org', true), '')::uuid \
                   AND upload_id = $1",
            )
            .bind(upload)
            .bind(f64::from(
                60_i32.saturating_mul(1 << attempts.clamp(0, 6)).min(3600),
            ))
            .bind(error)
            .execute(tx.as_mut())
            .await?
        }
    };
    Ok(())
}

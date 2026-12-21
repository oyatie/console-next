// SPDX-License-Identifier: LicenseRef-Proprietary
//! The schedule loop's pass over every tenant: a run never applied loses what it staged (sealed numbers, phones,
//! home address, email, note) at the staged-identity TTL, whether or not the tenant previews again.

use console_kernel_core::OrgId;
use console_platform_db::with_org_conn;
use uuid::Uuid;

use crate::import::identities;
use crate::{HrError, HrService};

impl HrService {
    /// Drops every tenant's staged import values older than its TTL. A tenant that fails is logged and left for
    /// the next pass.
    ///
    /// # Errors
    /// Only the tenant listing itself.
    // console-gate: audit-exempt import_staged_ttl_purge
    // Retention maintenance: it erases staged values the TTL setting already condemned, as the preview's own
    // purge does; nothing a person decided changes, so no audit row is written.
    pub async fn purge_expired_import_stages(&self) -> Result<(), String> {
        let orgs: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM platform_list_organizations()")
            // rls-arming: ok platform_list_organizations() is the SECURITY DEFINER id-only tenant discovery; each purge below runs under with_org_conn
            .fetch_all(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
        for org in orgs {
            let purged =
                with_org_conn::<_, _, HrError>(&self.pool, OrgId::from_uuid(org), move |tx| {
                    Box::pin(async move { identities::purge_expired(tx, org).await })
                })
                .await;
            if let Err(error) = purged {
                tracing::warn!(org = %org, code = error.code, "expired import stages could not be dropped");
            }
        }
        Ok(())
    }
}

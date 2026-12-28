// SPDX-License-Identifier: LicenseRef-Proprietary
use console_hr_domain::import::plan::ENTITY_UNDECIDED;
use console_kernel_core::OrgId;
use console_platform_db::with_org_conn;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{HrError, HrService};

impl HrService {
    /// The day's comparison of the company stored beside each person with the legal entity they are placed at, in every
    /// tenant. It puts right what a release that did not know the rule wrote, and returns how many: every command keeps
    /// the two together, so a number above 0 on an ordinary day is a fault to look for, and the log names the tenant. One
    /// that fails is logged and left for the next day.
    pub async fn compare_companies_with_placements(&self) -> u64 {
        let orgs: Result<Vec<Uuid>, sqlx::Error> =
            sqlx::query_scalar("SELECT id FROM platform_list_organizations()")
                // rls-arming: ok platform_list_organizations() is the SECURITY DEFINER id-only tenant discovery; each comparison below runs under with_org_conn
                .fetch_all(&self.pool)
                .await;
        let orgs = match orgs {
            Ok(orgs) => orgs,
            Err(error) => {
                tracing::warn!(%error, "company names not compared: tenants could not be listed");
                return 0;
            }
        };
        let mut corrected = 0;
        for org in orgs.into_iter().map(OrgId::from_uuid) {
            match name_as_placed(&self.pool, org).await {
                Ok(0) => {}
                Ok(count) => {
                    corrected += count;
                    tracing::warn!(org = %org, count, "company names of this tenant did not match their placements and were put right");
                }
                Err(error) => {
                    tracing::warn!(org = %org, error = %error.message, "this company's names were not compared with its placements; the next day's run does it");
                }
            }
        }
        tracing::info!(corrected, "company names compared with the placements");
        corrected
    }
}

/// A person whose company still reads "undecided", or who works for one legal entity under the name of another or an
/// earlier one, gets the name of the one they are placed at. A text that is no legal entity's name is somebody's own and
/// stays, as does the name of their time for someone who left.
async fn name_as_placed(pool: &PgPool, org: OrgId) -> Result<u64, HrError> {
    with_org_conn::<_, _, HrError>(pool, org, move |tx| {
        Box::pin(async move {
            let named = sqlx::query(
                "UPDATE employees e SET company = named.name \
                   FROM employment_resolved_assignments a \
                   CROSS JOIN LATERAL (SELECT x.name FROM legal_entity_revisions x \
                          WHERE x.org_id = a.org_id AND x.legal_entity_id = a.legal_entity_id \
                          ORDER BY x.effective_from > entity_today(), abs(x.effective_from - entity_today()), x.version DESC \
                          LIMIT 1) named \
                  WHERE a.org_id = $1 AND e.org_id = $1 AND e.id = a.employee_id AND e.company <> named.name \
                    AND (e.company = $2 OR (a.employment_status <> 'EXITED' AND e.company IN ( \
                          SELECT r.name FROM legal_entity_revisions r WHERE r.org_id = $1)))",
            )
            .bind(*org.as_uuid())
            .bind(ENTITY_UNDECIDED)
            .execute(tx.as_mut())
            .await?;
            Ok(named.rows_affected())
        })
    })
    .await
}

/// A legal entity's new name recorded ahead of its day reaches the people's records on that day; the week behind it
/// covers a runner that stood still.
pub(super) async fn refresh_company_names(pool: &PgPool, org: OrgId) -> Result<(), HrError> {
    with_org_conn::<_, _, HrError>(pool, org, move |tx| {
        Box::pin(async move {
            sqlx::query(
                "SELECT employee_companies_follow($1, r.legal_entity_id) \
                 FROM (SELECT DISTINCT legal_entity_id FROM legal_entity_revisions WHERE org_id = $1 \
                   AND version > 1 AND effective_from BETWEEN entity_today() - 7 AND entity_today()) r",
            )
            .bind(*org.as_uuid())
            .execute(tx.as_mut())
            .await?;
            Ok(())
        })
    })
    .await
}

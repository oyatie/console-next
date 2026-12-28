// SPDX-License-Identifier: LicenseRef-Proprietary
use console_hr_domain::import::plan::ENTITY_UNDECIDED;
use console_kernel_core::{AuditAction, AuditEvent, AuditSource, OrgId, TraceContext};
use console_ontology_canonical_adapter_postgres::employment::name_companies_as_placed;
use console_platform_db::{with_audits, with_org_conn};
use serde_json::json;
use sqlx::PgPool;
use time::OffsetDateTime;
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
                // rls-arming: ok platform_list_organizations() is the SECURITY DEFINER id-only tenant discovery; each comparison below runs under with_audits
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

/// One tenant's comparison; the audit trail says how many it put right and whose, the first hundred of them by id. A day
/// without a finding is not in it.
async fn name_as_placed(pool: &PgPool, org: OrgId) -> Result<u64, HrError> {
    with_audits::<_, _, HrError>(pool, org, move |tx| {
        Box::pin(async move {
            let people = name_companies_as_placed(tx, org, ENTITY_UNDECIDED).await?;
            if people.is_empty() {
                return Ok((0, Vec::new()));
            }
            let named = &people[..people.len().min(100)];
            let event = AuditEvent::new(
                None,
                AuditAction::new("employee.company_name.compare").map_err(HrError::from_kernel)?,
                "organization",
                org.as_uuid().to_string(),
                TraceContext::generate(),
                OffsetDateTime::now_utc(),
            )
            .with_source(AuditSource::Scheduler)
            .with_org(org)
            .with_snapshots(
                None,
                Some(json!({ "put_right": people.len(), "employee_ids": named })),
            );
            Ok((people.len() as u64, vec![event]))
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

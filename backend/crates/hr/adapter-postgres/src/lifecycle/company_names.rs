// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::OrgId;
use console_platform_db::with_org_conn;
use sqlx::PgPool;

use crate::HrError;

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

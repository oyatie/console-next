// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{PgCedarError, PgCedarPolicyStore, authored_from_row, draft_rows::draft_row_conn};
use console_kernel_core::KernelError;
use console_platform_authz::cedar_pbac::authoring::{
    self, AuthoredPolicy, SimRequest, SimulationOutcome,
};
use console_platform_db::with_org_snapshot;
use console_platform_request_context::current_org;
use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;

/// The original outcome remains the decision with the optional draft applied.
/// Both additional fields are present together only for a draft comparison.
#[derive(Debug, serde::Serialize)]
pub struct PolicySimulation {
    pub outcome: SimulationOutcome,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub current_outcome: Option<SimulationOutcome>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub draft_updated_at: Option<OffsetDateTime>,
}

// Live decisions and simulations use exactly the same enforced catalog filter.
pub(super) async fn enforced_policies(
    conn: &mut PgConnection,
) -> Result<Vec<AuthoredPolicy>, PgCedarError> {
    let rows = sqlx::query(
        r#"
        SELECT c.id, c.generated_policy_text
        FROM cedar_policy_catalog_entries c
        WHERE c.status = 'enforced'
          AND c.generated_policy_text IS NOT NULL
          AND NOT EXISTS (
              SELECT 1 FROM ont_object_policies a
              WHERE a.cedar_policy_id = c.id AND a.org_id = c.org_id
          )
        "#,
    )
    .fetch_all(conn)
    .await?;
    Ok(rows.iter().map(authored_from_row).collect())
}

impl PgCedarPolicyStore {
    /// Read both inputs at one tenant snapshot. Release the connection before
    /// evaluating Cedar and keep the baseline vector unchanged until it is scored.
    pub async fn simulate_policy(
        &self,
        request: &SimRequest,
        draft_id: Option<Uuid>,
    ) -> Result<PolicySimulation, PgCedarError> {
        let Some(id) = draft_id else {
            let active = self.load_enforced_policies().await?;
            return Ok(PolicySimulation {
                outcome: authoring::simulate(&active, request),
                current_outcome: None,
                draft_updated_at: None,
            });
        };
        let org = current_org().map_err(KernelError::from)?;
        let (mut active, draft) =
            with_org_snapshot::<_, _, PgCedarError>(&self.pool, org, move |tx| {
                Box::pin(async move {
                    let draft = draft_row_conn(tx.as_mut(), id).await?;
                    let active = enforced_policies(tx.as_mut()).await?;
                    Ok((active, draft))
                })
            })
            .await?;
        let current = authoring::simulate(&active, request);
        active.push(AuthoredPolicy::new(
            format!("draft:{id}"),
            draft.generated_policy_text,
        ));
        Ok(PolicySimulation {
            outcome: authoring::simulate(&active, request),
            current_outcome: Some(current),
            draft_updated_at: Some(draft.updated_at),
        })
    }
}

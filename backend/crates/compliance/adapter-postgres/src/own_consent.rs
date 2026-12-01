// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person's own location consent: one row per person (UNIQUE (user_id)), whose
//! branch records where it was given.
use super::*;

impl PgComplianceStore {
    /// The person's consent row, whichever branch it was given in.
    pub async fn own_consent(
        &self,
        user_id: UserId,
    ) -> Result<Option<LocationConsent>, PgComplianceError> {
        let user_uuid = *user_id.as_uuid();
        let org = current_org().map_err(KernelError::from)?;
        let row = with_org_conn::<_, _, PgComplianceError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query!(
                    r#"
            SELECT id, user_id, branch_id, status,
                   granted_at, suspended_at, resumed_at, withdrawn_at, updated_at
            FROM location_consents
            WHERE user_id = $1
            "#,
                    user_uuid,
                )
                .fetch_optional(tx.as_mut())
                .await?)
            })
        })
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        Ok(Some(LocationConsent::from_persisted(
            PersistedLocationConsent {
                id: ConsentId::from_uuid(row.id),
                user_id: UserId::from_uuid(row.user_id),
                branch_id: BranchId::from_uuid(row.branch_id),
                state: LocationConsentState::from_db_str(&row.status)?,
                granted_at: row.granted_at,
                suspended_at: row.suspended_at,
                resumed_at: row.resumed_at,
                withdrawn_at: row.withdrawn_at,
                updated_at: row.updated_at,
            },
        )))
    }

    /// The open home branch of the active employee linked to this active account:
    /// the workplace a first consent is recorded in when the request names none.
    pub async fn linked_home_branch(
        &self,
        user_id: UserId,
    ) -> Result<Option<BranchId>, PgComplianceError> {
        let user_uuid = *user_id.as_uuid();
        let org = current_org().map_err(KernelError::from)?;
        let branch = with_org_conn::<_, _, PgComplianceError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                Ok(sqlx::query_scalar::<_, uuid::Uuid>(
                    "SELECT e.home_branch_id FROM users u \
                     JOIN employees e ON e.id = u.employee_id AND e.org_id = u.org_id \
                     JOIN branches b ON b.id = e.home_branch_id AND b.org_id = e.org_id \
                     WHERE u.id = $1 AND u.is_active AND e.employment_status = 'ACTIVE' \
                       AND b.deactivated_at IS NULL",
                )
                .bind(user_uuid)
                .fetch_optional(tx.as_mut())
                .await?)
            })
        })
        .await?;
        Ok(branch.map(BranchId::from_uuid))
    }
}

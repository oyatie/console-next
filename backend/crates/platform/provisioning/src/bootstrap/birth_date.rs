// SPDX-License-Identifier: LicenseRef-Proprietary
use crate::{ONE_DAY, ProvisioningError};
use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext};
use console_platform_authz::custom_role_features_tx;
use console_platform_db::insert_audit_event;
use sqlx::{Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

/// What a code that lives for days asks beside itself: the birth date on file now, so a corrected one
/// counts. Every wrong one is written down under the person it was for, and the last uses the code up.
/// An account that got access since is no plain login any more, so its code ends after the day every
/// other code lives.
pub(super) async fn require_birth_date_tx(
    tx: &mut Transaction<'_, Postgres>,
    credential_id: Uuid,
    given: Option<&str>,
    now: OffsetDateTime,
) -> Result<(), ProvisioningError> {
    let (right, day_over, access, org, user): (Option<bool>, bool, bool, Uuid, Uuid) = sqlx::query_as(
        "SELECT to_char(e.birth_date, 'YYMMDD') = $2, \
                COALESCE(c.starts_at, c.issued_at) + $4::interval <= $3, \
                cardinality(u.roles) > 0 OR EXISTS ( \
                    SELECT 1 FROM access_grants g WHERE g.org_id = u.org_id AND g.account_id = u.id \
                       AND g.status <> 'REVOKED' AND (g.valid_to IS NULL OR g.valid_to > $3)), \
                u.org_id, u.id \
           FROM auth_bootstrap_credentials c \
           JOIN users u ON u.id = c.user_id AND u.org_id = c.org_id \
           LEFT JOIN person_employees_current e ON e.id = u.employee_id AND e.org_id = u.org_id \
          WHERE c.id = $1",
    )
    .bind(credential_id)
    .bind(given.unwrap_or_default())
    .bind(now)
    .bind(ONE_DAY)
    .fetch_one(tx.as_mut())
    .await?;
    let ended = day_over
        && (access
            || !custom_role_features_tx(tx, OrgId::from_uuid(org), user)
                .await?
                .is_empty());
    match (right, ended) {
        (_, true) | (None, _) => Err(ProvisioningError::InvalidBootstrapCredential),
        _ if given.is_none() => Err(ProvisioningError::BirthDateRequired),
        (Some(true), _) => Ok(()),
        (Some(false), _) => {
            let tries_left: i16 = sqlx::query_scalar(
                "UPDATE auth_bootstrap_credentials SET birth_date_tries = birth_date_tries - 1, \
                        revoked_at = CASE WHEN birth_date_tries = 1 THEN $2 END, \
                        revoked_reason = CASE WHEN birth_date_tries = 1 THEN 'birth_date_failed' END \
                  WHERE id = $1 RETURNING birth_date_tries",
            )
            .bind(credential_id)
            .bind(now)
            .fetch_one(tx.as_mut())
            .await?;
            // No actor: whoever typed it proved nothing.
            let audit = AuditEvent::new(
                None,
                AuditAction::new("auth.otp.birth_date_failed")?,
                "user",
                user.to_string(),
                TraceContext::generate(),
                now,
            )
            .with_org(OrgId::from_uuid(org))
            .with_snapshots(
                None,
                Some(
                    serde_json::json!({ "credential_id": credential_id, "tries_left": tries_left }),
                ),
            );
            insert_audit_event(tx, &audit).await?;
            Err(ProvisioningError::WrongBirthDate)
        }
    }
}

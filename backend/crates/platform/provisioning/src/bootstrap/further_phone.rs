// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::OrgId;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Whether a session came from an open code its owner made on a signed-in phone. The passkey asserted for that code
/// stands for the one a new phone cannot assert, so this session registers one passkey beside the existing ones.
/// The mark alone also stands on recovery codes, so the record of who made the code decides.
pub async fn adds_further_phone_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    family: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM auth_legacy_otp_family_sources s \
           JOIN auth_bootstrap_credentials b ON b.id = s.source_id AND b.org_id = s.org_id \
          WHERE s.family_id = $1 AND s.org_id = $2 AND b.single_use \
            AND b.consumed_at IS NULL AND b.revoked_at IS NULL AND b.expires_at > clock_timestamp() \
            AND EXISTS (SELECT 1 FROM audit_events a \
                 WHERE a.org_id = s.org_id AND a.target_type = 'auth_bootstrap_credential' AND a.target_id = b.id::text \
                   AND a.action = 'auth.passkey.enroll_handoff_issued' AND a.actor = s.user_id))",
    )
    .bind(family)
    .bind(*org.as_uuid())
    .fetch_one(tx.as_mut())
    .await
}

// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::OrgId;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// Whether a session came from an open code its owner made on a signed-in phone. The passkey asserted for that code
/// stands for the one a new phone cannot assert, so this session registers one passkey beside the existing ones. Only
/// the making of that code sets its mark; every other code has none.
pub async fn adds_further_phone_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    family: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM auth_legacy_otp_family_sources s \
           JOIN auth_bootstrap_credentials b ON b.id = s.source_id AND b.org_id = s.org_id \
          WHERE s.family_id = $1 AND s.org_id = $2 AND b.adds_passkey \
            AND b.consumed_at IS NULL AND b.revoked_at IS NULL AND b.expires_at > clock_timestamp())",
    )
    .bind(family)
    .bind(*org.as_uuid())
    .fetch_one(tx.as_mut())
    .await
}

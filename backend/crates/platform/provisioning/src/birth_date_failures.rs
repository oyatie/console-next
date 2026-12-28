// SPDX-License-Identifier: LicenseRef-Proprietary
//! First sign-in codes that ended because somebody typed a wrong birth date too often: the person cannot get in,
//! or a stranger holds their slip. Whoever hands out logins finds them in their inbox.

use crate::work_ends_at_tx;
use console_kernel_core::{BranchScope, OrgId};
use console_platform_authz::push_account_in_scope;
use sqlx::{Postgres, QueryBuilder, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

pub struct BirthDateFailure {
    pub user_id: Uuid,
    pub display_name: String,
    pub failed_at: OffsetDateTime,
}

/// Those still waiting among the accounts the reader manages: a newer code, a passkey, a closed login or the last day at
/// work settles one.
/// The caller's transaction is armed to `org`.
pub async fn open_birth_date_failures_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    managed: &BranchScope,
    now: OffsetDateTime,
) -> Result<Vec<BirthDateFailure>, sqlx::Error> {
    let mut waiting = QueryBuilder::<Postgres>::new(
        "SELECT u.id, u.display_name, c.revoked_at FROM auth_bootstrap_credentials c \
           JOIN person_accounts_current u ON u.org_id = c.org_id AND u.id = c.user_id AND u.is_active \
          WHERE c.org_id = ",
    );
    waiting
        .push_bind(*org.as_uuid())
        .push(
            " AND c.revoked_reason = 'birth_date_failed' \
              AND NOT EXISTS (SELECT 1 FROM auth_bootstrap_credentials newer \
                WHERE newer.user_id = c.user_id AND newer.issued_at > c.issued_at) \
              AND NOT EXISTS (SELECT 1 FROM auth_webauthn_credentials k WHERE k.user_id = c.user_id) AND ",
        );
    push_account_in_scope(&mut waiting, managed);
    waiting.push(" ORDER BY c.revoked_at, u.id");
    let rows: Vec<(Uuid, String, OffsetDateTime)> =
        waiting.build_query_as().fetch_all(tx.as_mut()).await?;
    let mut open = Vec::with_capacity(rows.len());
    for (user_id, display_name, failed_at) in rows {
        let ends = work_ends_at_tx(tx, org, user_id).await?;
        if ends.is_none_or(|end| end > now) {
            open.push(BirthDateFailure {
                user_id,
                display_name,
                failed_at,
            });
        }
    }
    Ok(open)
}

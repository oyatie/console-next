// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{KernelError, OrgId, UserId};
use console_platform_authz::access::{has_left_tx, work_day};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::PgOrgError;

/// The daily run closes the login of somebody who has left, so one given to them now would close without a word.
pub(crate) async fn refuse_leaver_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    employee: Uuid,
) -> Result<(), PgOrgError> {
    let today = work_day(time::OffsetDateTime::now_utc());
    if has_left_tx(tx, *org.as_uuid(), employee, today).await? {
        return Err(
            KernelError::conflict("the last working day of this employee is over")
                .with_code("account_link.refuse.employee_left")
                .into(),
        );
    }
    Ok(())
}

/// A leaver still opens their own certificates with this login and its passkeys: linked to somebody else, it would open that person's.
pub(crate) async fn refuse_former_login_tx(
    tx: &mut Transaction<'_, Postgres>,
    account: UserId,
) -> Result<(), PgOrgError> {
    let former: bool =
        sqlx::query_scalar("SELECT former_until IS NOT NULL FROM users WHERE id = $1")
            .bind(account.as_uuid())
            .fetch_one(tx.as_mut())
            .await?;
    if former {
        return Err(KernelError::conflict(
            "this login still opens the certificates of a former employee",
        )
        .with_code("account_link.refuse.former_login")
        .into());
    }
    Ok(())
}

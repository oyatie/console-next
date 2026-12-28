// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::{KernelError, OrgId};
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

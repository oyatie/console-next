// SPDX-License-Identifier: LicenseRef-Proprietary
//! Which stored accounts name one bank and carry the code of another, or a code on no list. They
//! stay as they are: whoever may edit the account is told, and decides.
use console_refdata_domain::bank::check;
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

use crate::HrError;

/// The bank codes and names on file that do not fit together, each as `code<TAB>name`. A tenant's
/// accounts share a few dozen pairs, so the list is read once and the rows are matched in SQL.
pub(crate) async fn doubtful_pairs_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<Vec<String>, HrError> {
    let pairs: Vec<(String, String)> = sqlx::query_as(
        "SELECT DISTINCT bank_code, bank_name FROM employee_bank_accounts WHERE org_id = $1",
    )
    .bind(org)
    .fetch_all(tx.as_mut())
    .await?;
    Ok(pairs
        .into_iter()
        .filter(|(code, name)| check(code, name).is_some())
        .map(|(code, name)| format!("{code}\t{name}"))
        .collect())
}

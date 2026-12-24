// SPDX-License-Identifier: LicenseRef-Proprietary
//! Where the four social insurances cover people on a day, for a caller that changes their
//! placement.

use time::Date;
use uuid::Uuid;

use crate::{PgEntityError, Tx};

/// One insurer's cover of one person.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct InsuredAt {
    pub employee_id: Uuid,
    /// Where the person is placed.
    pub workplace_id: Uuid,
    pub insurer: String,
    /// The workplace the cover is established at; `None` where none is recorded that day.
    pub insured_workplace_id: Option<Uuid>,
}

/// Every insurer's row of each of `people` placed on `on`, from what this transaction sees.
///
/// # Errors
/// Database faults.
pub async fn insured_at_in_tx(
    tx: &mut Tx<'_>,
    people: &[Uuid],
    on: Date,
) -> Result<Vec<InsuredAt>, PgEntityError> {
    Ok(sqlx::query_as(
        "SELECT a.employee_id, a.workplace_id, i.insurer, \
           CASE WHEN r.status IN ('ESTABLISHED', 'ESTABLISHED_NUMBER_PENDING') \
             THEN COALESCE(r.main_workplace_id, a.workplace_id) END AS insured_workplace_id \
         FROM employment_assignments a CROSS JOIN unnest(ARRAY['NPS', 'NHIS', 'EI', 'IACI']) AS i(insurer) \
         LEFT JOIN LATERAL (SELECT r.status, r.main_workplace_id FROM workplace_insurance_revisions r \
           WHERE r.org_id = a.org_id AND r.workplace_id = a.workplace_id AND r.insurer = i.insurer AND r.effective_from <= $2 \
           ORDER BY r.effective_from DESC, r.version DESC LIMIT 1) r ON true \
         WHERE a.employee_id = ANY($1) AND a.superseded_at IS NULL \
           AND a.valid_from <= $2 AND (a.valid_to IS NULL OR a.valid_to > $2)",
    )
    .bind(people)
    .bind(on)
    .fetch_all(tx.as_mut())
    .await?)
}

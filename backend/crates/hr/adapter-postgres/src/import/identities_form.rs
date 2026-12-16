// SPDX-License-Identifier: LicenseRef-Proprietary
//! Form-entry sealed RRN persistence using the import identity claim lock.

use console_hr_domain::import::rrn_value::SealedRrn;
use sqlx::Postgres;
use uuid::Uuid;

use super::identities::lock_recording;
use crate::HrError;
use crate::rrn::govern;

/// The form command uses the import identity writer and its tenant-wide claim lock.
/// `who`: the tenant, the recording user and the employee.
pub(crate) async fn record_form(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    who: (Uuid, Uuid, Uuid),
    sealed: SealedRrn,
    v2_candidates: &[Vec<u8>],
) -> Result<time::OffsetDateTime, HrError> {
    let (org, _, employee) = who;
    lock_recording(tx, org).await?;
    let (mine, theirs) = holders(tx, org, employee, &sealed, v2_candidates).await?;
    let recorded: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM employee_rrn WHERE org_id=$1 AND employee_id=$2)",
    )
    .bind(org)
    .bind(employee)
    .fetch_one(tx.as_mut())
    .await?;
    if recorded || mine {
        return Err(govern::refused(
            http::StatusCode::CONFLICT,
            "rrn_already_recorded",
            "resident registration number is already recorded",
        ));
    }
    if theirs {
        return Err(in_use());
    }
    insert(tx, who, sealed).await
}

/// Replaces the person's number: the one on record moves to history as its mask only, with
/// who replaced it and why, and the new one is sealed in its place. A number
/// another person holds now is refused; a number only history names is not counted.
pub(crate) async fn correct_form(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    who: (Uuid, Uuid, Uuid),
    sealed: SealedRrn,
    v2_candidates: &[Vec<u8>],
    (reason, note): (&str, Option<&str>),
) -> Result<time::OffsetDateTime, HrError> {
    let (org, actor, employee) = who;
    lock_recording(tx, org).await?;
    let (mine, theirs) = holders(tx, org, employee, &sealed, v2_candidates).await?;
    if theirs {
        return Err(in_use());
    }
    if mine {
        return Err(govern::refused(
            http::StatusCode::UNPROCESSABLE_ENTITY,
            "rrn_unchanged",
            "this is the number on record",
        ));
    }
    // History keeps the mask only: no blind index, which with its key gives the number back.
    let replaced = sqlx::query(
        "WITH old AS (DELETE FROM employee_rrn WHERE org_id = $1 AND employee_id = $2 RETURNING *) \
         INSERT INTO employee_rrn_history (org_id, employee_id, masked, source, recorded_by, \
                recorded_at, replaced_by, reason_code, note) \
         SELECT org_id, employee_id, masked, source, recorded_by, recorded_at, $3, $4, $5 FROM old",
    )
    .bind(org)
    .bind(employee)
    .bind(actor)
    .bind(reason)
    .bind(note)
    .execute(tx.as_mut())
    .await?;
    if replaced.rows_affected() == 0 {
        return Err(govern::refused(
            http::StatusCode::CONFLICT,
            "rrn_not_recorded",
            "no number is recorded to correct; record it instead",
        ));
    }
    insert(tx, who, sealed).await
}

fn in_use() -> HrError {
    govern::refused(
        http::StatusCode::CONFLICT,
        "rrn_in_use",
        "resident registration number is already in use",
    )
}

/// Whether `employee` holds the number now, and whether anyone else does.
async fn holders(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    employee: Uuid,
    sealed: &SealedRrn,
    v2_candidates: &[Vec<u8>],
) -> Result<(bool, bool), HrError> {
    let mut candidates = v2_candidates.to_vec();
    if let Some(primary) = &sealed.hmac_v2
        && !candidates.iter().any(|c| c == primary)
    {
        candidates.insert(0, primary.clone());
    }
    let has_v2 = !candidates.is_empty();
    Ok(sqlx::query_as(
        "SELECT COALESCE(bool_or(employee_id = $2), false), \
                COALESCE(bool_or(employee_id <> $2), false) \
           FROM employee_rrn WHERE org_id=$1 \
            AND ((rrn_hmac_v2 IS NOT NULL AND rrn_hmac_v2 = ANY($3)) \
                 OR ((rrn_hmac_v2 IS NULL OR NOT $5) AND rrn_hmac = $4))",
    )
    .bind(org)
    .bind(employee)
    .bind(&candidates)
    .bind(&sealed.hmac)
    .bind(has_v2)
    .fetch_one(tx.as_mut())
    .await?)
}

async fn insert(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    (org, actor, employee): (Uuid, Uuid, Uuid),
    sealed: SealedRrn,
) -> Result<time::OffsetDateTime, HrError> {
    Ok(sqlx::query_scalar(
        "INSERT INTO employee_rrn(org_id,employee_id,rrn_hmac,hmac_key_version,\
         rrn_hmac_v2,blind_index_version,ciphertext,nonce,dek_wrapped,dek_nonce,\
         key_version,masked,alg_id,kek_id,msg_id,commitment_tag,source,recorded_by) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,'FORM',$17) \
         RETURNING recorded_at",
    )
    .bind(org)
    .bind(employee)
    .bind(&sealed.hmac)
    .bind(sealed.hmac_key_version)
    .bind(sealed.hmac_v2.as_deref())
    .bind(sealed.blind_index_version)
    .bind(&sealed.ciphertext)
    .bind(&sealed.nonce)
    .bind(&sealed.dek_wrapped)
    .bind(&sealed.dek_nonce)
    .bind(sealed.key_version)
    .bind(&sealed.masked)
    .bind(sealed.alg_id.as_deref())
    .bind(sealed.kek_id.as_deref())
    .bind(sealed.msg_id.as_deref())
    .bind(sealed.commitment_tag.as_deref())
    .bind(actor)
    .fetch_one(tx.as_mut())
    .await?)
}

//! IMPORT-2 (decisions #25): the sealed resident registration numbers of
//! import rows. Staged at the preview (`data_import_row_identities`, never in
//! a raw row), read as keyed hashes by the plan, and moved to `employee_rrn`
//! when the run is applied. A run never applied loses them after
//! `import.staged_identity.ttl_days` (purged by the schedule loop's daily
//! pass, and at the tenant's next preview).

use std::collections::BTreeMap;

use console_hr_domain::import::rrn_value::{RrnVault, SealedRrn, birth_date_of};
use console_hr_domain::profile::enums::IdType;
use console_hr_domain::profile::identity::infer_id_type_from_seventh;
use console_settings_domain::SettingKey;
use sqlx::Postgres;
use uuid::Uuid;

use crate::HrError;
use crate::import::caps::settings_in_tx;
pub(crate) use crate::import::identities_form::{correct_form, record_form};
pub use crate::import::identities_record::record;
use crate::import::sheet::StagedIdentity;

/// Legacy v1 and tenant-bound v2+ blind-index hashes of one staged row.
#[derive(Clone)]
pub struct StagedRowHashes {
    pub v1: Vec<u8>,
    pub v2: Option<Vec<u8>>,
    pub v2_candidates: Vec<Vec<u8>>,
    pub id_type: Option<String>,
    pub inferred_id_type: Option<String>,
    pub sex_fallback: Option<String>,
    pub birth_date: Option<time::Date>,
    pub step_up_recorded: bool,
}

pub async fn stage(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
    rows: &[StagedIdentity],
) -> Result<(), HrError> {
    // One statement for the whole run: a 2,000-row roster is one round trip, not 2,000.
    let each = |f: fn(&StagedIdentity) -> Vec<u8>| rows.iter().map(f).collect::<Vec<_>>();
    let maybe = |f: fn(&StagedIdentity) -> Option<Vec<u8>>| rows.iter().map(f).collect::<Vec<_>>();
    let text = |f: fn(&StagedIdentity) -> Option<String>| rows.iter().map(f).collect::<Vec<_>>();
    let small = |f: fn(&StagedIdentity) -> Option<i16>| rows.iter().map(f).collect::<Vec<_>>();
    sqlx::query(
        "INSERT INTO data_import_row_identities (org_id, run_id, source_key, rrn_hmac, \
           hmac_key_version, rrn_hmac_v2, blind_index_version, ciphertext, nonce, \
           dek_wrapped, dek_nonce, key_version, masked, alg_id, kek_id, msg_id, commitment_tag, id_type, source) \
         SELECT $1, $2, t.*, 'PREVIEW' FROM unnest($3::TEXT[], $4::BYTEA[], $5::SMALLINT[], $6::BYTEA[], \
           $7::SMALLINT[], $8::BYTEA[], $9::BYTEA[], $10::BYTEA[], $11::BYTEA[], $12::SMALLINT[], $13::TEXT[], \
           $14::TEXT[], $15::TEXT[], $16::BYTEA[], $17::BYTEA[], $18::TEXT[]) AS t",
    )
    .bind(org)
    .bind(run)
    .bind(text(|r| Some(r.source_key.clone())))
    .bind(each(|r| r.sealed.hmac.clone()))
    .bind(small(|r| Some(r.sealed.hmac_key_version)))
    .bind(maybe(|r| r.sealed.hmac_v2.clone()))
    .bind(small(|r| r.sealed.blind_index_version))
    .bind(each(|r| r.sealed.ciphertext.clone()))
    .bind(each(|r| r.sealed.nonce.clone()))
    .bind(each(|r| r.sealed.dek_wrapped.clone()))
    .bind(each(|r| r.sealed.dek_nonce.clone()))
    .bind(small(|r| Some(r.sealed.key_version)))
    .bind(text(|r| Some(r.sealed.masked.clone())))
    .bind(text(|r| r.sealed.alg_id.clone()))
    .bind(text(|r| r.sealed.kek_id.clone()))
    .bind(maybe(|r| r.sealed.msg_id.clone()))
    .bind(maybe(|r| r.sealed.commitment_tag.clone()))
    .bind(text(|r| r.id_type.clone()))
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// Refuses a run older than the TTL key (409 `import_run_expired`).
pub async fn require_fresh_run(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<(), HrError> {
    let key = SettingKey::ImportStagedIdentityTtlDays;
    let days = settings_in_tx(tx, org, &[key])
        .await?
        .get(&key)
        .and_then(|v| v.as_int())
        .ok_or_else(|| HrError::internal("staged identity TTL did not resolve"))?;
    let expired: bool = sqlx::query_scalar(
        "SELECT created_at < now() - make_interval(days => $3::INT) FROM data_import_runs \
          WHERE org_id = $1 AND id = $2",
    )
    .bind(org)
    .bind(run)
    .bind(i32::try_from(days).unwrap_or(i32::MAX))
    .fetch_optional(tx.as_mut())
    .await?
    .unwrap_or(false);
    if expired {
        return Err(HrError {
            errors: None,
            status: http::StatusCode::CONFLICT,
            code: "import_run_expired",
            message: "the run is older than import.staged_identity.ttl_days; upload the file again"
                .to_owned(),
            refusals: None,
        });
    }
    Ok(())
}

/// A run whose registration number column could not be sealed at upload kept
/// none of those numbers: planning it would match and create people without
/// them, so it is refused until the file is read again with the vault up.
///
/// # Errors
/// 503 `import_rrn_unavailable`; a database fault.
pub async fn refuse_unsealed_identities(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org_uuid: Uuid,
    run_id: Uuid,
) -> Result<(), HrError> {
    let dropped: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM data_import_runs r \
           CROSS JOIN LATERAL jsonb_array_elements(COALESCE(r.mapping_profile->'notes', '[]')) n \
         WHERE r.org_id = $1 AND r.id = $2 AND n->>'reason' = 'rrn_unavailable')",
    )
    .bind(org_uuid)
    .bind(run_id)
    .fetch_one(tx.as_mut())
    .await?;
    if dropped {
        return Err(HrError {
            errors: None,
            status: http::StatusCode::SERVICE_UNAVAILABLE,
            code: "import_rrn_unavailable",
            message:
                "the registration numbers of this file could not be encrypted, so none were kept; \
                      read the file again once encryption is available"
                    .to_owned(),
            refusals: None,
        });
    }
    Ok(())
}

/// Drops the staged identities of this tenant's runs older than the TTL key.
pub async fn purge_expired(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<u64, HrError> {
    let key = SettingKey::ImportStagedIdentityTtlDays;
    let days = settings_in_tx(tx, org, &[key])
        .await?
        .get(&key)
        .and_then(|v| v.as_int())
        .ok_or_else(|| HrError::internal("staged identity TTL did not resolve"))?;
    let days = i32::try_from(days).unwrap_or(i32::MAX);
    crate::import::phones::drop_staged(tx, org, None, days).await?;
    crate::import::staged_facts::drop_staged(tx, org, None, days).await?;
    Ok(sqlx::query(
        "DELETE FROM data_import_row_identities WHERE org_id = $1 \
           AND created_at < now() - make_interval(days => $2::INT)",
    )
    .bind(org)
    .bind(days)
    .execute(tx.as_mut())
    .await?
    .rows_affected())
}

/// `source_key` -> v1 + v2+ blind-index hashes of the run's staged identities.
pub async fn run_hash_candidates(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
    vault: Option<&dyn RrnVault>,
) -> Result<BTreeMap<String, StagedRowHashes>, HrError> {
    use sqlx::Row;
    let rows = sqlx::query(
        "SELECT source_key, rrn_hmac, hmac_key_version, rrn_hmac_v2, blind_index_version, \
                ciphertext, nonce, dek_wrapped, dek_nonce, key_version, masked, \
                alg_id, kek_id, msg_id, commitment_tag, id_type, source \
         FROM data_import_row_identities WHERE org_id = $1 AND run_id = $2",
    )
    .bind(org)
    .bind(run)
    .fetch_all(tx.as_mut())
    .await?;
    let scoped = if rows.is_empty() {
        None
    } else {
        match vault {
            Some(v) => v
                .scoped_for_org(org)
                .await
                .map_err(|_| crate::rrn::unavailable())?,
            None => None,
        }
    };
    let vault = scoped.as_deref().or(vault);
    let mut out = BTreeMap::new();
    for row in &rows {
        let source_key: String = row.try_get("source_key")?;
        let id_type: Option<String> = row.try_get("id_type")?;
        let step_up_recorded =
            row.try_get::<Option<String>, _>("source")?.as_deref() == Some("STEP_UP");
        let sealed = sealed_from_row(row)?;
        let seventh = sealed
            .masked
            .as_bytes()
            .get(7)
            .and_then(|b| b.checked_sub(b'0'));
        let inferred_id_type = seventh
            .and_then(infer_id_type_from_seventh)
            .map(|t: IdType| t.as_str().to_owned());
        let sex_fallback = seventh
            .filter(|&d| matches!(d, 1..=8))
            .map(|d| if d % 2 == 1 { "MALE" } else { "FEMALE" }.to_owned());
        let birth_date = birth_date_of(&sealed.masked);
        let v2_candidates = match vault {
            Some(v) => v
                .blind_index_v2_candidates_from_sealed(org, &sealed)
                .map_err(|_| crate::rrn::unavailable())?,
            None => sealed.hmac_v2.clone().into_iter().collect(),
        };
        let v2 = v2_candidates.first().cloned().or(sealed.hmac_v2);
        out.insert(
            source_key,
            StagedRowHashes {
                v1: sealed.hmac,
                v2,
                v2_candidates,
                id_type,
                inferred_id_type,
                sex_fallback,
                birth_date,
                step_up_recorded,
            },
        );
    }
    Ok(out)
}

/// [`lock_recording`] waiting at most `wait` (a Postgres interval such as `2s`): false when it is
/// still held then. A short holder (a number recorded, a row staged, an apply starting) is waited
/// out; an apply holds it for its whole transaction, longer than a request may wait. A false
/// leaves the transaction aborted, so the caller refuses.
pub(crate) async fn lock_recording_within(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    wait: &str,
) -> Result<bool, HrError> {
    let previous: String = sqlx::query_scalar("SELECT current_setting('lock_timeout')")
        .fetch_one(tx.as_mut())
        .await?;
    sqlx::query("SELECT set_config('lock_timeout', $1, true)")
        .bind(wait)
        .execute(tx.as_mut())
        .await?;
    let taken = sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("employee_rrn:{org}"))
        .execute(tx.as_mut())
        .await;
    match taken {
        Ok(_) => {}
        // The lock wait, or the statement timeout cutting the wait short.
        Err(sqlx::Error::Database(e)) if matches!(e.code().as_deref(), Some("55P03" | "57014")) => {
            return Ok(false);
        }
        Err(e) => return Err(e.into()),
    }
    sqlx::query("SELECT set_config('lock_timeout', $1, true)")
        .bind(previous)
        .execute(tx.as_mut())
        .await?;
    Ok(true)
}

/// Serialize form and import writers: the blind-index indexes are not unique.
pub(crate) async fn lock_recording(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<(), HrError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
        .bind(format!("employee_rrn:{org}"))
        .execute(tx.as_mut())
        .await
        .inspect_err(console_platform_db::mark_recording_busy)?;
    Ok(())
}

/// [`lock_recording`] without a wait: false while somebody else holds it.
pub(crate) async fn try_lock_recording(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
) -> Result<bool, HrError> {
    let taken = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))");
    let key = format!("employee_rrn:{org}");
    Ok(taken.bind(key).fetch_one(tx.as_mut()).await?)
}

/// Drops what is left of the run's staged identities once settle finishes.
pub async fn drop_staged(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    org: Uuid,
    run: Uuid,
) -> Result<(), HrError> {
    sqlx::query("DELETE FROM data_import_row_identities WHERE org_id = $1 AND run_id = $2")
        .bind(org)
        .bind(run)
        .execute(tx.as_mut())
        .await?;
    Ok(())
}

/// A stored sealed value (`employee_rrn` or staging row) as the vault opens it.
pub fn sealed_from_row(row: &sqlx::postgres::PgRow) -> Result<SealedRrn, HrError> {
    use sqlx::Row;
    Ok(SealedRrn {
        hmac: row.try_get("rrn_hmac")?,
        hmac_key_version: row.try_get("hmac_key_version")?,
        hmac_v2: row.try_get("rrn_hmac_v2")?,
        blind_index_version: row.try_get("blind_index_version")?,
        ciphertext: row.try_get("ciphertext")?,
        nonce: row.try_get("nonce")?,
        dek_wrapped: row.try_get("dek_wrapped")?,
        dek_nonce: row.try_get("dek_nonce")?,
        key_version: row.try_get("key_version")?,
        masked: row.try_get("masked")?,
        alg_id: row.try_get("alg_id")?,
        kek_id: row.try_get("kek_id")?,
        msg_id: row.try_get("msg_id")?,
        commitment_tag: row.try_get("commitment_tag")?,
    })
}

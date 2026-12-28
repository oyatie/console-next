// SPDX-License-Identifier: LicenseRef-Proprietary
//! Audit rows lose their names, addresses and devices once their retention has passed.
//!
//! The chain hashes whole rows, so an emptied row no longer has the hash its seal covers. The job
//! that empties rows therefore signs an entry with the hash of each row before and after. Only the
//! key custody can sign it: a row that anybody else emptied or changed has no such entry, keeps its
//! own hash, and breaks its batch like any other edit.
use std::collections::HashMap;
use std::sync::Arc;

use console_kernel_core::{AuditAction, AuditEvent, OrgId, TraceContext};
use console_platform_db::with_audits;
use sqlx::{PgPool, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

use super::row::{AuditRow, format_ts, lp, row_hash};
use super::{
    AuditChainError, SELECT_BATCH_COLUMNS, SealSignError, SealSigner, hash32, lock_chain, sha256,
};

const DOMAIN_EXPIRY: &[u8] = b"console.audit-chain.expiry.v1";
/// The settings that give a row its retention; a row under neither is never emptied.
const RULES: [&str; 2] = [
    "audit.access_log.retention",
    "audit.permission_change.retention",
];
const BATCH: i32 = 500;
/// Each emptied row is written anew to the log volume that every customer shares.
/// shortcut: at most 10,000 rows of a company and rule a night; raise when a backlog takes a month.
const BATCHES_A_NIGHT: usize = 20;

type Hash = [u8; 32];

struct Entry {
    id: Uuid,
    org_id: Uuid,
    rule: String,
    years: i32,
    emptied_at: OffsetDateTime,
    /// Row, its hash when sealed, its hash since.
    rows: Vec<(Uuid, Hash, Hash)>,
}

impl Entry {
    fn digest(&self) -> Result<Hash, AuditChainError> {
        let mut buf = Vec::new();
        buf.extend_from_slice(self.id.as_bytes());
        buf.extend_from_slice(self.org_id.as_bytes());
        lp(&mut buf, self.rule.as_bytes());
        buf.extend_from_slice(&self.years.to_be_bytes());
        lp(&mut buf, format_ts(self.emptied_at)?.as_bytes());
        for (id, sealed, emptied) in &self.rows {
            buf.extend_from_slice(id.as_bytes());
            buf.extend_from_slice(sealed);
            buf.extend_from_slice(emptied);
        }
        Ok(sha256(DOMAIN_EXPIRY, &buf))
    }
}

/// The hash each row had when it was sealed: its own, or for an emptied row the one a signed entry names.
pub(super) async fn sealed_hashes(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    signer: &dyn SealSigner,
    rows: &[AuditRow],
) -> Result<Vec<Hash>, AuditChainError> {
    let mut hashes = rows.iter().map(row_hash).collect::<Result<Vec<_>, _>>()?;
    let emptied: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.emptied_at.is_some())
        .map(|row| row.id)
        .collect();
    if emptied.is_empty() {
        return Ok(hashes);
    }
    let known = signed_entries(tx, org_id, signer, &emptied).await?;
    for (row, hash) in rows.iter().zip(&mut hashes) {
        if let Some(sealed) = known.get(&(row.id, *hash)) {
            *hash = *sealed;
        }
    }
    Ok(hashes)
}

async fn signed_entries(
    tx: &mut Transaction<'_, Postgres>,
    org_id: Uuid,
    signer: &dyn SealSigner,
    ids: &[Uuid],
) -> Result<HashMap<(Uuid, Hash), Hash>, AuditChainError> {
    #[derive(sqlx::FromRow)]
    struct Stored {
        id: Uuid,
        rule: String,
        years: i32,
        emptied_at: OffsetDateTime,
        event_ids: Vec<Uuid>,
        sealed_hashes: Vec<Vec<u8>>,
        emptied_hashes: Vec<Vec<u8>>,
        signature: Vec<u8>,
        key_ref: String,
    }
    let stored: Vec<Stored> = sqlx::query_as(
        "SELECT id, rule, years, emptied_at, event_ids, sealed_hashes, emptied_hashes, signature, key_ref \
         FROM audit_expiries WHERE org_id = $1 AND event_ids && $2",
    )
    .bind(org_id)
    .bind(ids)
    .fetch_all(tx.as_mut())
    .await?;
    let mut known = HashMap::new();
    for entry in stored {
        // An entry that was damaged or not signed by us proves nothing: its rows keep their own hash.
        let Ok(rows) = entry
            .event_ids
            .into_iter()
            .zip(entry.sealed_hashes.into_iter().zip(entry.emptied_hashes))
            .map(|(id, (sealed, emptied))| {
                Ok((
                    id,
                    hash32(sealed, "sealed_hashes")?,
                    hash32(emptied, "emptied_hashes")?,
                ))
            })
            .collect::<Result<Vec<_>, AuditChainError>>()
        else {
            continue;
        };
        let rebuilt = Entry {
            id: entry.id,
            org_id,
            rule: entry.rule,
            years: entry.years,
            emptied_at: entry.emptied_at,
            rows,
        };
        match signer.verify(&rebuilt.digest()?, &entry.signature, &entry.key_ref) {
            Ok(true) => known.extend(rebuilt.rows.into_iter().map(|(id, s, e)| ((id, e), s))),
            Ok(false) | Err(SealSignError::KeyRef(_)) => {}
            Err(error) => return Err(error.into()),
        }
    }
    Ok(known)
}

async fn read(
    tx: &mut Transaction<'_, Postgres>,
    ids: &[Uuid],
) -> Result<Vec<AuditRow>, AuditChainError> {
    let sql = format!(
        "SELECT {SELECT_BATCH_COLUMNS} FROM audit_events WHERE id = ANY($1) ORDER BY created_at, id"
    );
    Ok(sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(ids)
        .fetch_all(tx.as_mut())
        .await?)
}

/// Empty every row of one company whose retention has passed and that no open review, finding,
/// evidence or legal hold still needs, as many as one night may take. Returns how many.
///
/// # Errors
/// Database failure, or a sealed chain without a signer: a row is never emptied unproven.
pub async fn empty_expired_rows(
    pool: &PgPool,
    org: OrgId,
    signer: Option<&Arc<dyn SealSigner>>,
) -> Result<usize, AuditChainError> {
    let mut total = 0;
    for rule in RULES {
        for _ in 0..BATCHES_A_NIGHT {
            let emptied = empty_batch(pool, org, rule, signer.cloned()).await?;
            total += emptied;
            if emptied < BATCH as usize {
                break;
            }
        }
    }
    Ok(total)
}

async fn empty_batch(
    pool: &PgPool,
    org: OrgId,
    rule: &'static str,
    signer: Option<Arc<dyn SealSigner>>,
) -> Result<usize, AuditChainError> {
    let org_id = *org.as_uuid();
    with_audits(pool, org, move |tx| {
        Box::pin(async move {
            lock_chain(tx, org_id).await?;
            let due: Vec<(Uuid, i32)> =
                sqlx::query_as("SELECT id, years FROM audit_rows_due($1, $2)")
                    .bind(rule)
                    .bind(BATCH)
                    .fetch_all(tx.as_mut())
                    .await?;
            let Some(&(_, years)) = due.first() else {
                return Ok((0, Vec::new()));
            };
            let ids: Vec<Uuid> = due.into_iter().map(|(id, _)| id).collect();
            let before = read(tx, &ids).await?;
            let emptied_at: OffsetDateTime = sqlx::query_scalar("SELECT audit_empty_rows($1, $2)")
                .bind(rule)
                .bind(&ids)
                .fetch_one(tx.as_mut())
                .await?;
            let after = read(tx, &ids).await?;
            let mut rows = Vec::with_capacity(ids.len());
            for (before, after) in before.iter().zip(&after) {
                rows.push((before.id, row_hash(before)?, row_hash(after)?));
            }
            let entry = Entry {
                id: Uuid::new_v4(),
                org_id,
                rule: rule.to_owned(),
                years,
                emptied_at,
                rows,
            };
            store(tx, &entry, signer.as_deref()).await?;
            let event = AuditEvent::new(
                None,
                AuditAction::new("audit.rows.emptied")
                    .map_err(|error| AuditChainError::Canonical(error.to_string()))?,
                "audit_events",
                entry.id.to_string(),
                TraceContext::generate(),
                emptied_at,
            )
            .with_org(org)
            .with_snapshots(
                None,
                Some(serde_json::json!({"rule": rule, "years": years, "rows": ids.len()})),
            );
            Ok((ids.len(), vec![event]))
        })
    })
    .await
}

/// Without a signer only a company that has no seal yet can go on: its later seals cover the row as it is then.
async fn store(
    tx: &mut Transaction<'_, Postgres>,
    entry: &Entry,
    signer: Option<&dyn SealSigner>,
) -> Result<(), AuditChainError> {
    let Some(signer) = signer else {
        let sealed: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM audit_chain_seals)")
            .fetch_one(tx.as_mut())
            .await?;
        return if sealed {
            Err(SealSignError::Unavailable("a sealed chain needs its signer".to_owned()).into())
        } else {
            Ok(())
        };
    };
    let signature = signer.sign(&entry.digest()?)?;
    let (ids, hashes): (Vec<_>, Vec<_>) = entry.rows.iter().map(|(id, s, e)| (*id, (s, e))).unzip();
    let (sealed, emptied): (Vec<&[u8]>, Vec<&[u8]>) =
        hashes.into_iter().map(|(s, e)| (&s[..], &e[..])).unzip();
    sqlx::query(
        "INSERT INTO audit_expiries (id, org_id, rule, years, emptied_at, event_ids, sealed_hashes, \
         emptied_hashes, signature, key_ref) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(entry.id)
    .bind(entry.org_id)
    .bind(&entry.rule)
    .bind(entry.years)
    .bind(entry.emptied_at)
    .bind(ids)
    .bind(sealed)
    .bind(emptied)
    .bind(signature)
    .bind(signer.key_ref())
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// The nightly run over every company, then over the rows that erased companies left. One company's
/// failure never stops the others, and its rows are tried again the next night.
pub async fn run_nightly(pool: &PgPool, signer: Option<&Arc<dyn SealSigner>>) {
    let orgs: Vec<Uuid> = match sqlx::query_scalar("SELECT id FROM platform_list_organizations()")
        // rls-arming: ok id-only tenant discovery; every company's rows are emptied under its own scope
        .fetch_all(pool)
        .await
    {
        Ok(orgs) => orgs,
        Err(error) => {
            tracing::error!(%error, "audit expiry: companies could not be listed");
            return;
        }
    };
    for org in orgs {
        match empty_expired_rows(pool, OrgId::from_uuid(org), signer).await {
            Ok(0) => {}
            Ok(rows) => tracing::info!(%org, rows, "audit rows past their retention emptied"),
            Err(error) => {
                tracing::error!(%org, %error, "audit rows past their retention could not be emptied");
            }
        }
    }
    for _ in 0..BATCHES_A_NIGHT {
        match sqlx::query_scalar::<_, i64>("SELECT audit_empty_erased_rows($1)")
            // rls-arming: ok SECURITY DEFINER over rows that belong to no company any more
            .bind(BATCH)
            .fetch_one(pool)
            .await
        {
            Ok(0) => break,
            Ok(rows) => tracing::info!(rows, "audit rows of erased companies emptied"),
            Err(error) => {
                tracing::error!(%error, "audit rows of erased companies could not be emptied");
                break;
            }
        }
    }
}

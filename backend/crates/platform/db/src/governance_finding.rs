//! Shared governance-finding upsert (BE-WF-HARDEN).
//!
//! Generalizes the near-identical `governance_findings` write that three
//! detectors each hand-rolled (financial self-approval, workflow self-approval,
//! integrity price-outlier) into one helper. Lives in `console-platform-db` (not
//! `console-integrity`, which owns the *domain* of governance findings) because
//! the layer-boundary gate forbids adapter-to-adapter dependencies: financial's
//! and workflow's adapter crates cannot depend on integrity's adapter crate,
//! but every adapter already depends on this platform crate.
//!
//! The caller supplies the transaction (already inside its own `with_audit`/
//! `with_audits` write), so the finding write shares the caller's tenant GUC
//! and commits atomically with the detection it records.

use std::{future::Future, pin::Pin};

use console_kernel_core::OrgId;
use sqlx::{Acquire, Postgres, Transaction};
use time::OffsetDateTime;
use uuid::Uuid;

/// Shape of an OPEN `governance_findings` row, upserted by
/// [`upsert_open_finding_tx`]. The caller builds `evidence` (including any
/// `exemption_reason`) and chooses `severity`/`score`/`subject_user_id`; this
/// module owns only the row shape and the ON CONFLICT key.
pub struct OpenFinding<'a> {
    pub detector_id: &'a str,
    pub entity_type: &'a str,
    pub entity_id: &'a str,
    /// Optional branch scope of the flagged record, or `None` for tenant-wide findings.
    pub branch_id: Option<Uuid>,
    /// The user the finding is about (self-approval detectors), or `None` for
    /// object-scoped findings (price outlier).
    pub subject_user_id: Option<Uuid>,
    pub score: f64,
    pub severity: &'a str,
    pub evidence: serde_json::Value,
}

/// Idempotently upsert an OPEN governance finding inside the caller's
/// transaction, keyed by `(org_id, detector_id, entity_type, entity_id)`. A
/// re-detection re-opens the finding and refreshes branch/score/severity/evidence.
///
/// This is the single owner of the `governance_findings` write shape, shared by
/// every detector that records a finding as a side effect of its own audited
/// write: financial + workflow self-approval SoD guards and the integrity
/// price-outlier detector. Runs on the armed `tx` (RLS-scoped as `console_rt`); the
/// caller commits.
pub async fn upsert_open_finding_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    finding: OpenFinding<'_>,
) -> Result<(), sqlx::Error> {
    let now = OffsetDateTime::now_utc();
    sqlx::query(
        r#"
        INSERT INTO governance_findings
            (id, org_id, detector_id, entity_type, entity_id,
             branch_id, subject_user_id, score, severity, evidence, status, detected_at, created_at, updated_at)
        VALUES
            ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'OPEN', $11, $11, $11)
        ON CONFLICT (org_id, detector_id, entity_type, entity_id) DO UPDATE
            SET branch_id   = EXCLUDED.branch_id,
                score       = EXCLUDED.score,
                severity    = EXCLUDED.severity,
                evidence    = EXCLUDED.evidence,
                status      = 'OPEN',
                detected_at = EXCLUDED.detected_at,
                updated_at  = EXCLUDED.updated_at
        "#,
    )
    .bind(Uuid::new_v4())
    .bind(*org.as_uuid())
    .bind(finding.detector_id)
    .bind(finding.entity_type)
    .bind(finding.entity_id)
    .bind(finding.branch_id)
    .bind(finding.subject_user_id)
    .bind(finding.score)
    .bind(finding.severity)
    .bind(sqlx::types::Json(finding.evidence))
    .bind(now)
    .execute(tx.as_mut())
    .await?;
    Ok(())
}

/// Check inside an already-armed tenant transaction (or savepoint) whether the
/// tenant is enrolled in the `integrity` release module and has not opted out
/// via `module.integrity.enabled`. Mirrors `TenantModule::Integrity` so
/// self-approval detectors perform zero detection queries and write zero
/// findings for tenants that have not enabled integrity review.
pub async fn integrity_module_enabled_in_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
) -> Result<bool, sqlx::Error> {
    let enrolled: Option<bool> = sqlx::query_scalar(
        "SELECT enabled FROM tenant_module_enrollments \
         WHERE org_id = $1 AND module_key = 'integrity' \
         ORDER BY revision DESC LIMIT 1",
    )
    .bind(*org.as_uuid())
    .fetch_optional(tx.as_mut())
    .await?;
    if enrolled != Some(true) {
        return Ok(false);
    }
    let settings = crate::settings_read::resolve_in_tx(
        tx.as_mut(),
        org,
        &[crate::settings_read::SettingKey::ModuleIntegrityEnabled],
        None,
        OffsetDateTime::now_utc(),
    )
    .await
    .map_err(|err| sqlx::Error::Protocol(format!("integrity module setting read failed: {err}")))?;
    Ok(matches!(
        settings
            .get(&crate::settings_read::SettingKey::ModuleIntegrityEnabled)
            .and_then(|res| res.as_ref().ok())
            .map(|resolved| resolved.value),
        Some(crate::settings_read::SettingValue::Bool(true))
    ))
}

/// Run best-effort governance finding detection reads and upsert inside a
/// PostgreSQL `SAVEPOINT` so neither detection reads nor the finding write can
/// ever refuse, abort, or fail the enclosing decision transaction.
///
/// Opens a nested savepoint (`tx.begin()`) before executing `work`. On any
/// error (opening the savepoint, running detection queries, upserting the
/// finding, or releasing the savepoint), only the savepoint is rolled back, a
/// warning is logged, and control returns cleanly so the enclosing decision
/// commits.
pub async fn run_best_effort_finding_tx<F>(
    tx: &mut Transaction<'_, Postgres>,
    detector_id: &'static str,
    entity_type: &'static str,
    entity_id: &str,
    work: F,
) where
    F: for<'sp, 'tx> FnOnce(
        &'sp mut Transaction<'tx, Postgres>,
    )
        -> Pin<Box<dyn Future<Output = Result<(), sqlx::Error>> + Send + 'sp>>,
{
    let mut savepoint = match tx.begin().await {
        Ok(sp) => sp,
        Err(err) => {
            tracing::warn!(
                %err,
                detector_id,
                entity_type,
                entity_id,
                "failed to open governance_findings savepoint; decision proceeds"
            );
            return;
        }
    };
    match work(&mut savepoint).await {
        Ok(()) => {
            if let Err(err) = savepoint.commit().await {
                tracing::warn!(
                    %err,
                    detector_id,
                    entity_type,
                    entity_id,
                    "failed to release governance_findings savepoint; decision proceeds"
                );
            }
        }
        Err(err) => {
            let _ = savepoint.rollback().await;
            tracing::warn!(
                %err,
                detector_id,
                entity_type,
                entity_id,
                "governance_findings detection or upsert failed; rolled back savepoint so decision commits"
            );
        }
    }
}

/// Best-effort variant of [`upsert_open_finding_tx`] isolated inside a
/// PostgreSQL `SAVEPOINT` so a finding write can never refuse or fail the
/// enclosing decision transaction. Callers that also perform detection reads
/// should use [`run_best_effort_finding_tx`] so both reads and writes run
/// inside the same savepoint.
pub async fn upsert_open_finding_best_effort_tx(
    tx: &mut Transaction<'_, Postgres>,
    org: OrgId,
    finding: OpenFinding<'_>,
) -> Result<(), sqlx::Error> {
    let detector_id = finding.detector_id;
    let entity_type = finding.entity_type;
    let entity_id = finding.entity_id;
    let mut savepoint = match tx.begin().await {
        Ok(sp) => sp,
        Err(err) => {
            tracing::warn!(
                %err,
                detector_id,
                entity_type,
                entity_id,
                "failed to open governance_findings savepoint; decision proceeds"
            );
            return Ok(());
        }
    };
    match upsert_open_finding_tx(&mut savepoint, org, finding).await {
        Ok(()) => {
            if let Err(err) = savepoint.commit().await {
                tracing::warn!(
                    %err,
                    detector_id,
                    entity_type,
                    entity_id,
                    "failed to release governance_findings savepoint; decision proceeds"
                );
            }
        }
        Err(err) => {
            let _ = savepoint.rollback().await;
            tracing::warn!(
                %err,
                detector_id,
                entity_type,
                entity_id,
                "governance_findings upsert failed; rolled back savepoint so decision commits"
            );
        }
    }
    Ok(())
}

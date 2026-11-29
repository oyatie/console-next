// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{Error, Postgres, Transaction, Uuid, payroll_sources_verified_on};

/// Read eligibility in the register's snapshot. Bank submission rechecks the
/// kernel and orders the original's admissibility against concurrent withdrawal.
pub(crate) async fn qualified(
    tx: &mut Transaction<'_, Postgres>,
    run: Uuid,
    version: i32,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM payroll_draft_runs r
        JOIN LATERAL(SELECT v.* FROM payroll_release_validations v WHERE (v.org_id,v.run_id)=(r.org_id,r.id)
          ORDER BY revision DESC LIMIT 1) v ON true
        JOIN docs_evidence_copies c ON (c.org_id,c.id)=(v.org_id,v.evidence_copy_id)
        JOIN docs_evidence_objects e ON (e.org_id,e.id)=(c.org_id,c.evidence_object_id)
        WHERE r.id=$1 AND v.action='APPROVE' AND v.calculation_version=$2 AND v.pay_date=coalesce(r.pay_date,r.period_end)
          AND v.gate=r.legal_basis->'release_gate' AND v.gate->>'rate_table_version'=$3
          AND c.digest_sha256=lower(v.gate#>>'{professional_validation,artifact_sha256}')
          AND c.copy_kind='ORIGINAL' AND c.size_bytes>0 AND c.worm_status='VERIFIED'
          AND (c.source_evidence_media_id IS NOT NULL OR c.storage_provider<>'worm-s3' OR EXISTS
            (SELECT 1 FROM docs_retained_originals r WHERE (r.org_id,r.object_id)=(e.org_id,e.id)
                AND r.retain_until > clock_timestamp())) AND e.disposed_at IS NULL AND e.admissibility_status='ADMISSIBLE')")
        .bind(run).bind(version).bind(format!("statutory-rates-{}",payroll_sources_verified_on())).fetch_one(tx.as_mut()).await?)
}

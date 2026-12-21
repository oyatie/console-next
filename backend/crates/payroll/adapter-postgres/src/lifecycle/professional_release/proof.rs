// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use std::collections::BTreeSet;

pub(super) async fn applicable(
    tx: &mut Transaction<'_, Postgres>,
    head: &RunHead,
    calc: i32,
    date: Date,
    gate: &Value,
) -> Result<String, Error> {
    let refuse = |s: &str| Error::LegalGate(s.to_owned());
    if Some(calc) != version(tx, head.id).await? || date != head.pay_date.unwrap_or(head.period_end)
    {
        return Err(refuse(
            "the reviewed calculation revision or pay date changed",
        ));
    }
    let input = parse_release_gate(gate)?;
    validate_release_gate(&input).map_err(|e| Error::LegalGate(e.message))?;
    let reviewed = input
        .professional_validation
        .as_ref()
        .ok_or_else(|| refuse("professional record missing"))?;
    if reviewed.reviewed_on > (time::OffsetDateTime::now_utc() + time::Duration::hours(9)).date()
        || input.rate_table_version != KR_RATE_TABLE_VERSION
        || input.golden_cases.len() > 150
        || input.official_source_urls.len() > 50
        || input.official_source_urls.iter().any(|s| {
            !s.starts_with("https://") || s.len() > 2048 || s.chars().any(char::is_whitespace)
        })
        || input
            .golden_cases
            .iter()
            .map(|c| &c.case_id)
            .collect::<BTreeSet<_>>()
            .len()
            != input.golden_cases.len()
        || input
            .golden_cases
            .iter()
            .any(|c| c.case_id.trim().is_empty())
    {
        return Err(refuse(
            "the professional record requires current dates, distinct reviewed cases, HTTPS sources and the run's kernel version",
        ));
    }
    let actual: Vec<String> = sqlx::query_scalar(
        "SELECT DISTINCT tax_table_version FROM payroll_current_line_calculations WHERE run_id=$1",
    )
    .bind(head.id)
    .fetch_all(tx.as_mut())
    .await?;
    if actual.is_empty()
        || actual.iter().any(|table| {
            !input.golden_cases.iter().any(|case| {
                case.inputs.tax_row.table_version == *table
                    && case.inputs.pay_date == date
                    && case.holds_for_assessment(head.period_end)
            })
        })
    {
        return Err(refuse(
            "reviewed cases must cover this pay date, the run's assessment month and each tax table used in the run",
        ));
    }
    Ok(reviewed.artifact_sha256.to_ascii_lowercase())
}

pub(super) async fn original(
    tx: &mut Transaction<'_, Postgres>,
    code: &str,
    digest: &str,
) -> Result<Uuid, Error> {
    sqlx::query_scalar("SELECT c.id FROM docs_evidence_objects e JOIN docs_evidence_copies c
        ON (c.org_id,c.evidence_object_id)=(e.org_id,e.id) WHERE e.code=$1 AND c.digest_sha256=$2
        AND e.disposed_at IS NULL AND e.admissibility_status='ADMISSIBLE' AND c.copy_kind='ORIGINAL'
        AND c.size_bytes>0 AND c.worm_status='VERIFIED' AND (c.source_evidence_media_id IS NOT NULL OR c.storage_provider<>'worm-s3' OR EXISTS
            (SELECT 1 FROM docs_retained_originals r WHERE (r.org_id,r.object_id)=(e.org_id,e.id)
                AND r.retain_until > clock_timestamp())) AND c.verified_at IS NOT NULL FOR SHARE OF e")
        .bind(code).bind(digest).fetch_optional(tx.as_mut()).await?
        .ok_or_else(||Error::LegalGate("an admissible verified original evidence copy must match the professional document digest".into()))
}

pub async fn verify_release(
    tx: &mut Transaction<'_, Postgres>,
    head: &RunHead,
    allow_historical: bool,
) -> Result<(), Error> {
    let Some(r) = latest(tx, head.id).await? else {
        return if allow_historical {
            super::super::validate_run_release_gate(&head.legal_basis)
        } else {
            Err(Error::LegalGate(
                "an independently approved professional record is required for bank submission"
                    .into(),
            ))
        };
    };
    if r.action != "APPROVE" || head.legal_basis.get("release_gate") != Some(&r.gate) {
        return Err(Error::LegalGate(
            "the latest professional review must be independently approved".into(),
        ));
    }
    let digest = applicable(tx, head, r.calculation_version, r.pay_date, &r.gate).await?;
    if original(tx, &r.evidence_code, &digest).await? != r.evidence_copy_id {
        return Err(Error::LegalGate(
            "the registered original evidence copy changed".into(),
        ));
    }
    Ok(())
}

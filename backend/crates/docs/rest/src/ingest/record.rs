// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) fn creation(
    actor: UserId,
    id: EvidenceObjectId,
    title: &str,
    reference: &str,
    r: RetainedOriginal,
) -> Result<CreateEvidenceObjectCommand, KernelError> {
    let now = OffsetDateTime::now_utc();
    let original_sha = Sha256Digest::new(r.original_sha256)?;
    let original = EvidenceStorageRef::new(
        "worm-s3",
        r.original_key,
        Some(r.bucket.clone()),
        Some(r.original_version),
    )?;
    let token = EvidenceStorageRef::new(
        "worm-s3",
        r.token_key,
        Some(r.bucket),
        Some(r.token_version),
    )?;
    Ok(CreateEvidenceObjectCommand {
        actor,
        title: title.into(),
        description: None,
        source: EvidenceSourceRef::new(
            EvidenceSourceType::ExternalDocument,
            id.to_string(),
            Some(reference.into()),
        )?,
        classification: EvidenceClassification::Confidential,
        record_owner_user_id: Some(actor),
        initial_custody_reason:
            "Original and signed RFC 3161 timestamp received under verified compliance retention"
                .into(),
        original: Some(RegisterEvidenceCopyInput {
            copy_kind: EvidenceCopyKind::Original,
            derivative_kind: None,
            parent_copy_id: None,
            storage: original,
            source_evidence_media_id: None,
            digest_sha256: original_sha.clone(),
            content_type: "application/octet-stream".into(),
            size_bytes: r.original_size,
            worm_status: WormStorageStatus::Pending,
            verified_at: None,
        }),
        tsa_proof: Some(TimestampAuthorityProofInput {
            status: TsaProofStatus::Verified,
            provider: "RFC 3161 trusted TSA".into(),
            policy_oid: None,
            serial_number: Some(r.tsa_serial),
            hash_algorithm: "SHA-256".into(),
            message_imprint_sha256: Some(original_sha),
            generated_at: Some(r.tsa_generated_at),
            accuracy_millis: None,
            ordering: None,
            tsa_cert_fingerprint_sha256: None,
            token_digest_sha256: Some(Sha256Digest::new(r.token_sha256)?),
            token_storage: Some(token),
            verified_at: Some(now),
            failure_reason: None,
        }),
        trace: TraceContext::generate(),
        occurred_at: now,
    })
}

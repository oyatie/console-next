// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

impl PgComplianceStore {
    // console-gate: state-changing-handler
    pub async fn create_evidence_binding(
        &self,
        command: CreateEvidenceBindingCommand,
    ) -> Result<EvidenceBinding, PgComplianceError> {
        validate_create_evidence_binding(&command)?;
        let org = current_org().map_err(KernelError::from)?;
        let org_uuid = *org.as_uuid();
        let id = uuid::Uuid::new_v4();
        with_audits::<_, EvidenceBinding, PgComplianceError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                if let Some(source) = command.source_audit_event_id {
                    let exists: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM audit_events WHERE org_id = $1 AND id = $2)",
                    )
                    .bind(org_uuid)
                    .bind(source)
                    .fetch_one(tx.as_mut())
                    .await?;
                    if !exists {
                        return Err(
                            KernelError::validation("source audit event is unavailable").into()
                        );
                    }
                }
                let row = sqlx::query(
                    r#"
                    INSERT INTO compliance_evidence_bindings (
                        id, org_id, control_id, obligation_id, evidence_target_type,
                        evidence_target_id, source_audit_event_id, status, confidence,
                        collected_at, collected_by, valid_from, valid_to, hash_sha256,
                        metadata, created_by, updated_by, created_at, updated_at
                    )
                    VALUES (
                        $1, $2, $3, $4, $5,
                        $6, $7, 'PROPOSED', $8,
                        $9, $10, $11, $12, $13,
                        $14, $15, $15, $16, $16
                    )
                    RETURNING id, control_id, obligation_id, evidence_target_type,
                              evidence_target_id, source_audit_event_id, status,
                              confidence, collected_at, collected_by, valid_from,
                              valid_to, hash_sha256, metadata, created_by, updated_by,
                              created_at, updated_at
                    "#,
                )
                .bind(id)
                .bind(org_uuid)
                .bind(command.control_id)
                .bind(command.obligation_id)
                .bind(command.evidence_target_type.as_db_str())
                .bind(command.evidence_target_id.trim())
                .bind(command.source_audit_event_id)
                .bind(command.confidence.as_db_str())
                .bind(command.collected_at)
                .bind(command.collected_by.map(|id| *id.as_uuid()))
                .bind(command.valid_from)
                .bind(command.valid_to)
                .bind(command.hash_sha256.as_deref().map(str::trim))
                .bind(command.metadata)
                .bind(*command.actor.as_uuid())
                .bind(command.occurred_at)
                .fetch_one(tx.as_mut())
                .await?;
                let item = evidence_binding_from_row(&row)?;
                let event = compliance_audit_event(
                    "compliance.evidence_binding.create",
                    command.actor,
                    "compliance_evidence_bindings",
                    item.id,
                    command.trace,
                    command.occurred_at,
                    None,
                    Some(relation_audit_snapshot(&item)?),
                )?
                .with_org(org);
                Ok((item, vec![event]))
            })
        })
        .await
    }

    /// Accept exactly one proposed binding under the current tenant scope.
    ///
    /// Evidence identity and provenance are never rewritten. The locked
    /// PROPOSED → ACCEPTED transition records before/after snapshots in the
    /// same transaction; a replay or raced decision is a truthful conflict.
    // console-gate: state-changing-handler
    pub async fn accept_evidence_binding(
        &self,
        command: AcceptEvidenceBindingCommand,
    ) -> Result<EvidenceBinding, PgComplianceError> {
        let org = current_org().map_err(KernelError::from)?;
        with_audits::<_, EvidenceBinding, PgComplianceError>(&self.pool, org, move |tx| {
            Box::pin(async move {
                let before_row = sqlx::query(
                    r#"
                    SELECT id, control_id, obligation_id, evidence_target_type,
                           evidence_target_id, source_audit_event_id, status,
                           confidence, collected_at, collected_by, valid_from,
                           valid_to, hash_sha256, metadata, created_by, updated_by,
                           created_at, updated_at
                    FROM compliance_evidence_bindings
                    WHERE id = $1
                    FOR UPDATE
                    "#,
                )
                .bind(command.id)
                .fetch_optional(tx.as_mut())
                .await?
                .ok_or_else(|| KernelError::not_found("evidence binding was not found"))?;
                let before = evidence_binding_from_row(&before_row)?;
                if before.status != EvidenceBindingStatus::Proposed {
                    return Err(KernelError::conflict(
                        "only a proposed evidence binding may be accepted",
                    )
                    .into());
                }
                if command.actor == before.created_by {
                    return Err(KernelError::forbidden(
                        "evidence acceptance requires an independent reviewer",
                    )
                    .into());
                }
                validate_evidence_status_transition(
                    before.status,
                    EvidenceBindingStatus::Accepted,
                )?;
                let after_row = sqlx::query(
                    r#"
                    UPDATE compliance_evidence_bindings
                    SET status = 'ACCEPTED', updated_by = $1, updated_at = $2
                    WHERE id = $3 AND status = 'PROPOSED'
                    RETURNING id, control_id, obligation_id, evidence_target_type,
                              evidence_target_id, source_audit_event_id, status,
                              confidence, collected_at, collected_by, valid_from,
                              valid_to, hash_sha256, metadata, created_by, updated_by,
                              created_at, updated_at
                    "#,
                )
                .bind(*command.actor.as_uuid())
                .bind(command.occurred_at)
                .bind(command.id)
                .fetch_optional(tx.as_mut())
                .await?
                .ok_or_else(|| {
                    KernelError::conflict("evidence binding changed before it could be accepted")
                })?;
                let after = evidence_binding_from_row(&after_row)?;
                let event = compliance_audit_event(
                    "compliance.evidence_binding.accept",
                    command.actor,
                    "compliance_evidence_bindings",
                    after.id,
                    command.trace,
                    command.occurred_at,
                    Some(relation_audit_snapshot(&before)?),
                    Some(relation_audit_snapshot(&after)?),
                )?
                .with_org(org);
                Ok((after, vec![event]))
            })
        })
        .await
    }
}

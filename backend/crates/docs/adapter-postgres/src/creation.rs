// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

impl PgDocsStore {
    pub async fn create_object(
        &self,
        command: CreateEvidenceObjectCommand,
    ) -> Result<EvidenceObjectDetail, PgDocsError> {
        self.create_with_receipt(command, EvidenceObjectId::new(), None)
            .await
    }

    pub async fn create_retained_object(
        &self,
        command: CreateEvidenceObjectCommand,
        id: EvidenceObjectId,
        request_sha256: String,
    ) -> Result<EvidenceObjectDetail, PgDocsError> {
        self.create_with_receipt(command, id, Some(request_sha256))
            .await
    }

    // console-gate: state-changing-handler
    async fn create_with_receipt(
        &self,
        command: CreateEvidenceObjectCommand,
        object_id: EvidenceObjectId,
        receipt: Option<String>,
    ) -> Result<EvidenceObjectDetail, PgDocsError> {
        let title = normalize_required_text(&command.title, 200, "title")?;
        let description =
            normalize_optional_text(command.description.clone(), 4_000, "description")?;
        let initial_reason = normalize_required_text(
            &command.initial_custody_reason,
            2_000,
            "initial_custody_reason",
        )?;
        let org = current_org().map_err(KernelError::from)?;
        let org_uuid = *org.as_uuid();
        let actor = command.actor;

        with_audits::<_, EvidenceObjectDetail, PgDocsError>(&self.pool, org, |tx| {
            Box::pin(async move {
                if let Some(request) = receipt.as_deref()
                    && let Some(existing) =
                        retained::previously_registered(tx, org, object_id, actor, request).await?
                {
                    return Ok((existing, Vec::new()));
                }
                let code = issue_evidence_code_tx(tx, org, command.occurred_at).await?;
                sqlx::query(
                    r#"
                    INSERT INTO docs_evidence_objects (
                        id, org_id, code, title, description, source_type, source_id, source_code,
                        classification, record_owner_user_id, current_custody_stage,
                        legal_hold_state, admissibility_status, created_by, updated_by,
                        created_at, updated_at
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                              'REGISTERED', 'CLEAR', 'REVIEW_NEEDED', $11, $11, $12, $12)
                    "#,
                )
                .bind(*object_id.as_uuid())
                .bind(org_uuid)
                .bind(code.as_str())
                .bind(&title)
                .bind(description.as_deref())
                .bind(command.source.source_type.as_db_str())
                .bind(&command.source.source_id)
                .bind(command.source.source_code.as_deref())
                .bind(command.classification.as_db_str())
                .bind(command.record_owner_user_id.map(|id| *id.as_uuid()))
                .bind(*actor.as_uuid())
                .bind(command.occurred_at)
                .execute(tx.as_mut())
                .await?;

                insert_custody_event_tx(
                    tx,
                    org,
                    object_id,
                    CustodyStage::Registered,
                    actor,
                    None,
                    None,
                    None,
                    initial_reason,
                    Some(command.source.clone()),
                    command.occurred_at,
                    true,
                )
                .await?;

                let mut copied = None;
                if let Some(original) = command.original.clone() {
                    if original.copy_kind != EvidenceCopyKind::Original {
                        return Err(KernelError::validation(
                            "create_object original copy must use copy_kind ORIGINAL",
                        )
                        .into());
                    }
                    let copy =
                        insert_copy_tx(tx, org, object_id, actor, original, command.occurred_at)
                            .await?;
                    copied = Some(copy);
                }

                if let Some(proof) = command.tsa_proof.clone() {
                    let Some(copy) = copied.as_ref() else {
                        return Err(KernelError::validation(
                            "tsa_proof requires an original copy in create_object",
                        )
                        .into());
                    };
                    insert_tsa_proof_tx(
                        tx,
                        org,
                        object_id,
                        copy.id,
                        copy.digest_sha256.clone(),
                        actor,
                        proof,
                        command.occurred_at,
                    )
                    .await?;
                }

                recompute_admissibility_tx(tx, object_id, actor, command.occurred_at).await?;
                let detail = fetch_detail_tx(tx, object_id)
                    .await?
                    .ok_or_else(|| KernelError::internal("created EV object was not readable"))?;
                if receipt.is_some()
                    && detail.object.admissibility_status != AdmissibilityStatus::Admissible
                {
                    return Err(KernelError::conflict(
                        "retained original and timestamp did not qualify",
                    )
                    .into());
                }
                let audit = evidence_audit_event(
                    "evidence_object.register",
                    Some(actor),
                    "evidence_object",
                    object_id,
                    command.trace,
                    command.occurred_at,
                )?
                .with_org(org)
                .with_snapshots(None, Some(object_snapshot(&detail.object)));
                Ok((detail, vec![audit]))
            })
        })
        .await
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn accepting_proposed_evidence_is_tenant_scoped_audited_and_not_replayable(pool: PgPool) {
    console_platform_request_context::scope_org(OrgId::one(), async move {
        let (actor, _branch) = seed_user_and_branch(&pool, "Evidence Approver").await;
        let (proposer, _) = seed_user_and_branch(&pool, "Evidence Proposer").await;
        let control_id = seed_compliance_control(&pool, actor).await;
        let store = PgComplianceStore::new(pool.clone());
        let created = store
            .create_evidence_binding(CreateEvidenceBindingCommand {
                actor: proposer,
                control_id,
                obligation_id: None,
                evidence_target_type: EvidenceTargetType::ExternalDocument,
                evidence_target_id: "K-ISMS-2026-001".to_owned(),
                source_audit_event_id: None,
                confidence: EvidenceConfidence::High,
                collected_at: None,
                collected_by: None,
                valid_from: None,
                valid_to: None,
                hash_sha256: None,
                metadata: serde_json::json!({"source": "audited-test"}),
                trace: TraceContext::generate(),
                occurred_at: datetime!(2026-07-24 09:00:00 UTC),
            })
            .await
            .unwrap();

        let accepted = store
            .accept_evidence_binding(AcceptEvidenceBindingCommand {
                actor,
                id: created.id,
                trace: TraceContext::generate(),
                occurred_at: datetime!(2026-07-24 10:00:00 UTC),
            })
            .await
            .unwrap();
        assert_eq!(accepted.status.as_db_str(), "ACCEPTED");
        assert_eq!(accepted.evidence_target_id, "K-ISMS-2026-001");
        assert_eq!(accepted.metadata, serde_json::json!({"source": "audited-test"}));

        let audit: (Option<serde_json::Value>, Option<serde_json::Value>) = sqlx::query_as(
            "SELECT before_snap, after_snap FROM audit_events WHERE action = 'compliance.evidence_binding.accept' AND target_id = $1",
        )
        .bind(created.id.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        let before = audit.0.expect("accept audit records the prior binding snapshot");
        let after = audit.1.expect("accept audit records the accepted binding snapshot");
        assert_eq!(before["status"], "PROPOSED");
        assert_eq!(after["status"], "ACCEPTED");
        assert_eq!(after["evidence_target_id"], "K-ISMS-2026-001");

        let replay = store
            .accept_evidence_binding(AcceptEvidenceBindingCommand {
                actor,
                id: created.id,
                trace: TraceContext::generate(),
                occurred_at: datetime!(2026-07-24 10:01:00 UTC),
            })
            .await
            .unwrap_err();
        assert_eq!(replay.kind(), console_kernel_core::ErrorKind::Conflict);
        let accept_audits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_events WHERE action = 'compliance.evidence_binding.accept' AND target_id = $1",
        )
        .bind(created.id.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(accept_audits, 1);
    })
    .await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn concurrent_evidence_acceptors_produce_one_accept_one_conflict_and_one_audit(pool: PgPool) {
    console_platform_request_context::scope_org(OrgId::one(), async move {
        let (actor, _branch) = seed_user_and_branch(&pool, "Concurrent Evidence Approver").await;
        let (proposer, _) = seed_user_and_branch(&pool, "Evidence Proposer").await;
        let control_id = seed_compliance_control(&pool, actor).await;
        let store = PgComplianceStore::new(pool.clone());
        let binding = store
            .create_evidence_binding(CreateEvidenceBindingCommand {
                actor: proposer,
                control_id,
                obligation_id: None,
                evidence_target_type: EvidenceTargetType::ExternalDocument,
                evidence_target_id: "K-ISMS-2026-RACE".to_owned(),
                source_audit_event_id: None,
                confidence: EvidenceConfidence::High,
                collected_at: None,
                collected_by: None,
                valid_from: None,
                valid_to: None,
                hash_sha256: None,
                metadata: serde_json::json!({"source": "race-test"}),
                trace: TraceContext::generate(),
                occurred_at: datetime!(2026-07-24 11:00:00 UTC),
            })
            .await
            .unwrap();

        let barrier = Arc::new(Barrier::new(2));
        let acceptor = |occurred_at| {
            let barrier = Arc::clone(&barrier);
            let store = store.clone();
            tokio::spawn(async move {
                barrier.wait().await;
                console_platform_request_context::scope_org(OrgId::one(), async move {
                    store
                        .accept_evidence_binding(AcceptEvidenceBindingCommand {
                            actor,
                            id: binding.id,
                            trace: TraceContext::generate(),
                            occurred_at,
                        })
                        .await
                })
                .await
            })
        };
        let first = acceptor(datetime!(2026-07-24 11:01:00 UTC));
        let second = acceptor(datetime!(2026-07-24 11:02:00 UTC));
        let results = [first.await.unwrap(), second.await.unwrap()];
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|result| result.as_ref().is_err_and(|error| error.kind() == console_kernel_core::ErrorKind::Conflict))
                .count(),
            1,
            "the loser must observe the committed state transition as a conflict"
        );

        let accept_audits: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM audit_events WHERE action = 'compliance.evidence_binding.accept' AND target_id = $1",
        )
        .bind(binding.id.to_string())
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(accept_audits, 1, "only the winning transition is audited");
    })
    .await;
}

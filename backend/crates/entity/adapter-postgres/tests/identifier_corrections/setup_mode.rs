// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup mode: identifiers corrected with nothing asked but the number; after go-live, reason and evidence.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_identifiers_are_corrected_with_no_evidence_or_reason_and_after_go_live_both_are_asked(
    owner: PgPool,
) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let entity = store
        .create_entity(&cmd(&actor), corporation(ENTITY_NAME, CRN))
        .await
        .unwrap()
        .record
        .id;
    let reg = store
        .create_registration(&cmd(&actor), entity, certificate("000-81-00009"))
        .await
        .unwrap()
        .record
        .id;
    let bare = |field: &str, value: &str| IdentifierCorrectionInput {
        field: Some(field.into()),
        value: Some(value.into()),
        ..IdentifierCorrectionInput::default()
    };
    // Setup (owner): the corrected number is all it takes; the audit keeps who did it and when.
    let console_entity_adapter_postgres::CorrectionOutcome::Applied(saved) = store
        .correct_registration_number(&cmd(&actor), reg, bare("brn", "000-81-00071"), None)
        .await
        .unwrap()
    else {
        panic!("expected applied correction")
    };
    assert_eq!(
        (
            saved.change_mode.as_str(),
            saved.record.brn.unwrap().value.as_str()
        ),
        ("SETUP", "0008100071")
    );
    let console_entity_adapter_postgres::CorrectionOutcome::Applied(saved) = store
        .correct_entity_identifier(&cmd(&actor), entity, bare("crn", FIXED_CRN), None)
        .await
        .unwrap()
    else {
        panic!("expected applied correction")
    };
    assert_eq!(saved.record.crn.unwrap().value, FIXED_CRN);
    let audited: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE org_id = $1 AND action IN \
         ('business_registration.correct_identifier', 'legal_entity.correct_identifier')",
    )
    .bind(ORG_A)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(audited, 2);
    // The history still shows each correction, as an entry typo unless a reason was given.
    assert_eq!(ledger(&owner, entity).await.len(), 2);
    let history = store
        .registration_history(&actor, reg, false)
        .await
        .unwrap();
    assert_eq!(history[0].reason_code.as_deref(), Some("TYPO_AT_ENTRY"));
    assert!(
        history[0]
            .changes
            .iter()
            .any(|c| c.field == "brn" && c.after.as_deref() == Some("0008100071"))
    );

    set_operating(&owner, ORG_A).await;
    let (_, fields, _) = code(
        store
            .correct_registration_number(&cmd(&actor), reg, bare("brn", "000-81-00009"), None)
            .await
            .unwrap_err(),
    );
    assert_eq!(
        fields,
        vec![
            ("document_id".into(), "required"),
            ("reason_code".into(), "required"),
        ]
    );
}

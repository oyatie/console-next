// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

#[test]
fn request_hash_is_stable_lowercase_sha256() {
    let body = CreateEngagement {
        customer_id: Uuid::from_u128(0x22222222_2222_2222_2222_222222222222),
        customer_document_id: Some(Uuid::from_u128(0x11111111_1111_1111_1111_111111111111)),
        ontology_instance_id: Some(Uuid::from_u128(0x33333333_3333_3333_3333_333333333333)),
        title: " Stabilize operations ".to_owned(),
        idempotency_key: "stable-hash-fixture".to_owned(),
    };

    let hash = request_hash(&body);

    assert_eq!(
        hash,
        "9b6be0adc1d8155f7b4f54313c7039792b8b31638f411ae7f041233dbe7e672c"
    );
    assert_eq!(hash.len(), 64);
    assert!(
        hash.bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    );
}

#[test]
fn missing_org_request_context_fails_closed() {
    let error = rest_error_from_request_context(RequestContextError::MissingOrg);

    assert_eq!(error.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(error.code, "internal");
    assert_eq!(error.message, "no tenant context is bound");
}

#[test]
fn idempotency_payload_mismatch_is_a_conflict() {
    let error = RestError::conflict_or_db(DbError::Sqlx(sqlx::Error::Protocol(
        "idempotency key was already used with a different request payload".into(),
    )));

    assert_eq!(error.status, StatusCode::CONFLICT);
    assert_eq!(error.code, "conflict");
    assert_eq!(
        error.message,
        "idempotency key was already used with a different request payload"
    );
}

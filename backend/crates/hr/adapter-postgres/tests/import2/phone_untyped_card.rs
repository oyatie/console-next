// SPDX-License-Identifier: LicenseRef-Proprietary
//! A phone kept without an employment profile is seen, revealed and guarded
//! like a profile's: the card shows its mask to a manager only, the governed
//! reveal returns it, and a later self-service change blocks the rollback.

use console_hr_adapter_postgres::me_profile::UpdateMeProfileRequest;
use console_hr_adapter_postgres::rrn::{FieldRevealRequest, RevealField, reveal_binding};
use console_hr_domain::import::rollback::BlockerKind;
use console_platform_test_support::soft_passkey::passkey_service;
use serde_json::json;
use sqlx::PgPool;

use crate::harness::importer;
use crate::own_row_makers::sign_in;
use crate::phone_untyped::{applied, phone};
use crate::rrn_governed::{key, proof};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_card_shows_a_phone_kept_without_a_profile_to_a_manager_only(pool: PgPool) {
    let i = importer(pool).await;
    applied(&i, "").await;
    let (id, _, _) = i.person("Untyped Person").await;
    let detail =
        i.f.hr
            .employee_detail(i.f.principal.clone(), id)
            .await
            .unwrap();
    let wire = serde_json::to_value(&detail).unwrap();
    assert!(wire["employment"].is_null());
    assert!(wire.get("pending_employment").is_none());
    assert_eq!(wire["phone_e164"], json!("010-••••-5678"));
    let read_only = serde_json::to_value(detail.redact_for_reader()).unwrap();
    assert!(read_only.get("phone_e164").is_none());

    // With a profile the phone stays where it was: on the employment.
    applied(&i, "REGULAR").await;
    let typed = serde_json::to_value(
        i.f.hr
            .employee_detail(i.f.principal.clone(), id)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(typed["employment"]["phone_e164"], json!("010-••••-5678"));
    assert!(typed.get("phone_e164").is_none());
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_governed_reveal_returns_a_phone_kept_without_a_profile(pool: PgPool) {
    let i = importer(pool.clone()).await;
    applied(&i, "").await;
    let (id, _, _) = i.person("Untyped Person").await;
    let mut key = key(&pool, &i).await;
    let proof = proof(
        &pool,
        &i,
        &mut key,
        reveal_binding(id, RevealField::Phone.as_str(), "IDENTITY_VERIFICATION"),
    )
    .await;
    let request = FieldRevealRequest {
        field: RevealField::Phone,
        reason_code: "IDENTITY_VERIFICATION".into(),
        note: None,
        step_up: Some(proof),
    };
    let shown =
        i.f.hr
            .reveal_field(
                i.f.principal.clone(),
                id,
                request,
                None,
                Some(&passkey_service()),
            )
            .await
            .unwrap();
    assert_eq!(shown.value, json!("+821012345678"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_later_self_service_phone_change_blocks_the_rollback_typed_or_not(pool: PgPool) {
    for (kind, name) in [("", "Untyped Person"), ("REGULAR", "Untyped Person")] {
        let mut i = importer(pool.clone()).await;
        let run = applied(&i, kind).await;
        let (id, _, _) = i.person(name).await;
        sqlx::query("UPDATE users SET employee_id = $1 WHERE id = $2")
            .bind(id)
            .bind(*i.f.principal.user_id.as_uuid())
            .execute(&i.owner)
            .await
            .unwrap();
        i.f.hr
            .update_me_profile(
                i.f.principal.clone(),
                UpdateMeProfileRequest {
                    bank_account: None,
                    phone: Some(Some("010-1234-0002".into())),
                    emergency_contacts: None,
                },
                None,
            )
            .await
            .unwrap();
        assert_eq!(phone(&i, id).await.as_deref(), Some("+821012340002"));
        // After go-live the person's own edit holds the run's rollback (in setup it goes back with it).
        i.operating().await;
        sign_in(&mut i, "Undoing Clerk").await;
        let preview =
            i.f.hr
                .preview_import_rollback(i.f.principal.clone(), run)
                .await
                .unwrap();
        assert!(
            preview
                .blockers
                .iter()
                .any(|b| b.employee_id == id && b.kind == BlockerKind::ChangedSince),
            "{kind:?}: {:?}",
            preview.blockers
        );
    }
}

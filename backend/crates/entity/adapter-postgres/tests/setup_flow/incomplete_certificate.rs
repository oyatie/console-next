// SPDX-License-Identifier: LicenseRef-Proprietary
//! A business registration certificate typed in part is kept as it was typed and awaits
//! confirmation until the rest is entered, in setup and after go-live. Synthetic data.
use super::*;
use console_entity_adapter_postgres::{PgEntityError, PgEntityStore};
use console_entity_application::{
    Actor, CloseLegalEntity, RegistrationStatusInput, RegistrationView, Revision,
};
use console_entity_domain::business_type::BusinessTypeInput;
use console_entity_domain::registration::RegistrationInput;

/// The number, the taxpayer type, the opening date and the item; no sector, address, tax office
/// nor whether one certificate covers every workplace.
fn typed() -> RegistrationInput {
    RegistrationInput {
        brn: Some("000-81-00009".into()),
        opened_on: Some("2020-03-02".into()),
        business_types: vec![BusinessTypeInput {
            is_main: Some(true),
            item: Some("Software development".into()),
            ..BusinessTypeInput::default()
        }],
        tax_type: Some("01".into()),
        ..RegistrationInput::default()
    }
}

async fn company(store: &PgEntityStore, actor: &Actor) -> Uuid {
    store
        .create_entity(&cmd(actor), corporation("Incomplete Co", "000211-0006241"))
        .await
        .unwrap()
        .record
        .id
}

async fn revise(
    store: &PgEntityStore,
    actor: &Actor,
    seen: &RegistrationView,
    input: RegistrationInput,
) -> Result<RegistrationView, PgEntityError> {
    let rev = Revision {
        expected_version: seen.current.as_ref().map(|c| c.version),
        effective_from: Some("2020-03-02".into()),
        reason_code: Some("CORRECTION".into()),
        input,
    };
    let status = RegistrationStatusInput {
        status: Some("CONTINUING".into()),
        status_since: None,
        status_until: None,
    };
    store
        .revise_registration(&cmd(actor), seen.id, rev, status)
        .await
        .map(|saved| saved.record)
}

/// The change mode of the certificate's latest record.
async fn mode(owner: &PgPool, registration: Uuid) -> String {
    sqlx::query_scalar(
        "SELECT change_mode FROM business_registration_revisions WHERE registration_id = $1 \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(registration)
    .fetch_one(owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_certificate_typed_in_part_is_kept_and_completed_one_fact_at_a_time(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let entity = company(&store, &actor).await;
    let kept = store
        .create_registration(&cmd(&actor), entity, typed())
        .await
        .unwrap()
        .record;
    assert!(kept.needs_confirmation);
    assert_eq!(kept.brn.as_ref().unwrap().value, "0008100009");
    let state = kept.current.as_ref().unwrap();
    assert_eq!(state.opened_on, Some(time::macros::date!(2020 - 03 - 02)));
    assert_eq!(state.tax_type.unwrap().as_str(), "01");
    assert_eq!(
        (
            state.business_types[0].sector_as_printed.as_str(),
            state.business_types[0].item_as_printed.as_str()
        ),
        ("", "Software development")
    );
    assert!(state.unit_taxation.is_none() && state.business_address.is_none());
    let unit = |e: console_entity_application::LegalEntityView| e.current.unwrap().vat_unit_mode;
    assert_eq!(
        unit(store.get_entity(&actor, entity, true).await.unwrap()),
        None,
        "nothing typed says how the company files"
    );

    // One more fact: still awaiting the rest.
    let more = RegistrationInput {
        tax_office_label: Some("Samseong".into()),
        ..typed()
    };
    let more = revise(&store, &actor, &kept, more).await.unwrap();
    assert!(more.needs_confirmation);
    assert_eq!(mode(&owner, more.id).await, "MIGRATION");

    let whole = revise(&store, &actor, &more, certificate("000-81-00009"))
        .await
        .unwrap();
    assert!(!whole.needs_confirmation);
    assert_eq!(mode(&owner, whole.id).await, "SETUP");
    assert_eq!(
        unit(store.get_entity(&actor, entity, true).await.unwrap()),
        Some(VatUnitMode::PerWorkplace)
    );
    // Whole once, whole for good.
    let (_, fields, _) = code(revise(&store, &actor, &whole, typed()).await.unwrap_err());
    assert!(fields.contains(&("tax_office_label".to_owned(), "required")));
}

/// A company known by its name alone awaits its kind: the certificate's number names it once the
/// certificate is whole, whether it was typed in one go or one fact at a time.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_certificate_completed_later_confirms_its_company(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let named = console_entity_domain::legal_entity::LegalEntityInput {
        name: Some("Named Co.".into()),
        ..Default::default()
    };
    let entity = store.create_entity(&cmd(&actor), named).await.unwrap();
    let entity = entity.record.id;
    let state = async || -> (bool, Option<String>) {
        sqlx::query_as("SELECT needs_confirmation, biz_kind FROM legal_entities WHERE id = $1")
            .bind(entity)
            .fetch_one(&owner)
            .await
            .unwrap()
    };
    let kept = store
        .create_registration(&cmd(&actor), entity, typed())
        .await
        .unwrap()
        .record;
    let more = RegistrationInput {
        tax_office_label: Some("Samseong".into()),
        ..typed()
    };
    let more = revise(&store, &actor, &kept, more).await.unwrap();
    assert_eq!(state().await, (true, None), "still typed in part");
    revise(&store, &actor, &more, certificate("000-81-00009"))
        .await
        .unwrap();
    assert_eq!(state().await, (false, Some("CORPORATION".into())));
}

/// After go-live a legal entity may have no certificate, so one typed in part is kept there too;
/// the company closes with it as with any other.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_certificate_typed_in_part_is_kept_and_closes_with_its_company(
    owner: PgPool,
) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let entity = company(&store, &actor).await;
    set_operating(&owner, ORG_A).await;
    let (_, fields, _) = code(
        store
            .create_registration(&cmd(&actor), entity, RegistrationInput::default())
            .await
            .unwrap_err(),
    );
    assert_eq!(fields, [("brn".to_owned(), "required")]);
    let kept = store
        .create_registration(&cmd(&actor), entity, typed())
        .await
        .unwrap()
        .record;
    assert!(kept.needs_confirmation);
    let close = CloseLegalEntity {
        closed_on: Some("2026-01-31".into()),
        reason_code: Some("DISSOLVED".into()),
    };
    store
        .close_entity(&cmd(&actor), entity, close, port())
        .await
        .unwrap();
    let (status, items): (String, i64) = sqlx::query_as(
        "SELECT r.status, (SELECT count(*) FROM business_registration_business_types t \
           WHERE t.revision_id = r.id) \
         FROM business_registration_revisions r WHERE r.registration_id = $1 \
         ORDER BY r.version DESC LIMIT 1",
    )
    .bind(kept.id)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!((status.as_str(), items), ("CLOSED", 1));
}

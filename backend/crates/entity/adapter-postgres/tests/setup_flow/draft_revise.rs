// SPDX-License-Identifier: LicenseRef-Proprietary
//! A record the import drafted is revised one fact at a time during setup: its name alone, its
//! opening date alone or its address alone, with nothing else it does not know yet. It stays a
//! draft (the migration shape, awaiting confirmation) until it is complete; a complete revise
//! confirms it. After go-live a confirmed record still needs its full state. Synthetic data.
use super::go_live_from_import::drafted;
use super::*;
use console_entity_adapter_postgres::PgEntityError;
use console_entity_application::Revision;
use console_entity_domain::legal_entity::LegalEntityInput;
use console_entity_domain::workplace::WorkplaceInput;

const ENTITY: (&str, &str) = (
    "SELECT version, effective_from, change_mode FROM legal_entity_revisions \
     WHERE legal_entity_id = $1 ORDER BY version DESC LIMIT 1",
    "SELECT needs_confirmation FROM legal_entities WHERE id = $1",
);
const WORKPLACE: (&str, &str) = (
    "SELECT version, effective_from, change_mode FROM workplace_revisions \
     WHERE workplace_id = $1 ORDER BY version DESC LIMIT 1",
    "SELECT needs_confirmation FROM workplaces WHERE id = $1",
);

/// The record's latest revision: `(version, effective_from, change_mode)`.
async fn latest(owner: &PgPool, of: (&'static str, &str), id: Uuid) -> (i32, time::Date, String) {
    sqlx::query_as(of.0)
        .bind(id)
        .fetch_one(owner)
        .await
        .unwrap()
}

async fn pending(owner: &PgPool, of: (&str, &'static str), id: Uuid) -> bool {
    sqlx::query_scalar(of.1)
        .bind(id)
        .fetch_one(owner)
        .await
        .unwrap()
}

async fn revise_entity(
    owner: &PgPool,
    store: &console_entity_adapter_postgres::PgEntityStore,
    actor: &console_entity_application::Actor,
    id: Uuid,
    input: LegalEntityInput,
) -> Result<(), PgEntityError> {
    let (version, from, _) = latest(owner, ENTITY, id).await;
    let rev = Revision {
        expected_version: Some(version),
        effective_from: Some(from.to_string()),
        reason_code: Some("CORRECTION".into()),
        input,
    };
    store.revise_entity(&cmd(actor), id, rev).await.map(drop)
}

async fn revise_workplace(
    owner: &PgPool,
    store: &console_entity_adapter_postgres::PgEntityStore,
    actor: &console_entity_application::Actor,
    id: Uuid,
    input: WorkplaceInput,
) -> Result<(), PgEntityError> {
    let (version, from, _) = latest(owner, WORKPLACE, id).await;
    let rev = Revision {
        expected_version: Some(version),
        effective_from: Some(from.to_string()),
        reason_code: Some("CORRECTION".into()),
        input: WorkplaceInput {
            status: Some("CONTINUING".into()),
            ..input
        },
    };
    store
        .revise_workplace(&cmd(actor), id, rev, port())
        .await
        .map(drop)
}

fn named(name: &str) -> LegalEntityInput {
    LegalEntityInput {
        name: Some(name.into()),
        ..LegalEntityInput::default()
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_drafted_legal_entity_takes_a_new_name_alone_and_stays_a_draft(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, _) = drafted(&owner, &actor).await[0];
    revise_entity(
        &owner,
        &store,
        &actor,
        entity,
        named("Renamed Synthetic Co."),
    )
    .await
    .unwrap();
    let (_, _, mode) = latest(&owner, ENTITY, entity).await;
    assert_eq!(mode, "MIGRATION");
    assert!(pending(&owner, ENTITY, entity).await);
    let name: String = sqlx::query_scalar(
        "SELECT name FROM legal_entity_revisions WHERE legal_entity_id = $1 ORDER BY version DESC LIMIT 1",
    )
    .bind(entity)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(name, "Renamed Synthetic Co.");
}

/// After its certificate the record knows its kind, but not yet its representatives, number or head office.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_drafted_corporation_with_its_certificate_takes_a_new_name_alone(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, _) = drafted(&owner, &actor).await[0];
    store
        .create_registration(&cmd(&actor), entity, certificate("000-81-00009"))
        .await
        .unwrap();
    let corporation = LegalEntityInput {
        biz_kind: Some("CORPORATION".into()),
        ..named("Renamed Synthetic Co.")
    };
    revise_entity(&owner, &store, &actor, entity, corporation)
        .await
        .unwrap();
    let kind: Option<String> =
        sqlx::query_scalar("SELECT biz_kind FROM legal_entities WHERE id = $1")
            .bind(entity)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(kind.as_deref(), Some("CORPORATION"));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_complete_revise_confirms_the_drafted_legal_entity(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, _) = drafted(&owner, &actor).await[0];
    let mut full = corporation("Synthetic Complete Co.", "000211-0006241");
    full.representatives = vec!["Sample Person".into()];
    revise_entity(&owner, &store, &actor, entity, full)
        .await
        .unwrap();
    assert!(!pending(&owner, ENTITY, entity).await);
    let (_, _, mode) = latest(&owner, ENTITY, entity).await;
    assert_eq!(mode, "SETUP");
}

/// The fallback is for drafts: a complete record sent with less than its full state is refused, never emptied.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_complete_legal_entity_is_never_revised_back_into_a_draft(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let mut full = corporation("Synthetic Whole Co.", "000211-0006241");
    full.representatives = vec!["Sample Person".into()];
    let id = store
        .create_entity(&cmd(&actor), full)
        .await
        .unwrap()
        .record
        .id;
    let refused = revise_entity(&owner, &store, &actor, id, named("Renamed Whole Co."))
        .await
        .unwrap_err();
    assert!(
        matches!(refused, PgEntityError::Refused(r) if r.fields.iter().any(|f| f.code == "required"))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_confirmed_legal_entity_still_needs_its_full_state(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let mut full = corporation("Synthetic Live Co.", "000211-0006241");
    full.representatives = vec!["Sample Person".into()];
    let id = store
        .create_entity(&cmd(&actor), full)
        .await
        .unwrap()
        .record
        .id;
    set_operating(&owner, ORG_A).await;
    let refused = revise_entity(&owner, &store, &actor, id, named("Renamed Live Co."))
        .await
        .unwrap_err();
    assert!(
        matches!(refused, PgEntityError::Refused(r) if r.fields.iter().any(|f| f.code == "required"))
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_drafted_workplace_takes_its_opening_date_its_address_or_its_name_alone(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (_, [_, plant]) = drafted(&owner, &actor).await[0];
    let opened = WorkplaceInput {
        name: Some("Plant 0".into()),
        opened_on: Some("2020-03-02".into()),
        ..WorkplaceInput::default()
    };
    revise_workplace(&owner, &store, &actor, plant, opened)
        .await
        .unwrap();
    let renamed = WorkplaceInput {
        name: Some("Plant Renamed".into()),
        ..WorkplaceInput::default()
    };
    revise_workplace(&owner, &store, &actor, plant, renamed)
        .await
        .unwrap();
    assert!(pending(&owner, WORKPLACE, plant).await);
    let (_, _, mode) = latest(&owner, WORKPLACE, plant).await;
    assert_eq!(mode, "MIGRATION");
    let complete = WorkplaceInput {
        name: Some("Plant Renamed".into()),
        address: Some(address("Teheran-ro 152")),
        opened_on: Some("2020-03-02".into()),
        ..WorkplaceInput::default()
    };
    revise_workplace(&owner, &store, &actor, plant, complete)
        .await
        .unwrap();
    assert!(!pending(&owner, WORKPLACE, plant).await);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_confirmed_workplace_still_needs_its_address(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (_, [(plant, _), _]) = two_workplaces(&store, &actor).await;
    set_operating(&owner, ORG_A).await;
    let renamed = WorkplaceInput {
        name: Some("Plant Renamed".into()),
        opened_on: Some("2020-03-02".into()),
        ..WorkplaceInput::default()
    };
    let refused = revise_workplace(&owner, &store, &actor, plant, renamed)
        .await
        .unwrap_err();
    assert!(
        matches!(refused, PgEntityError::Refused(r) if r.fields.iter().any(|f| f.field == "address"))
    );
}

/// Go-live no longer waits for a drafted legal entity, and it locks every legal entity's identity:
/// a draft still missing its kind is completed after go-live through the governed number
/// correction, which the plain revise refuses and names.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_drafted_legal_entity_is_completed_through_the_identifier_correction(
    owner: PgPool,
) {
    use console_kernel_core::TraceContext;
    use console_onboarding_adapter_postgres::{OnboardingActor, PgOnboardingStore};
    sqlx::query("TRUNCATE terms_documents CASCADE")
        .execute(&owner)
        .await
        .unwrap();
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    // rls-arming: ok test fixture makes the founder the tenant's sole ops holder.
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
        .bind(actor.user.as_uuid())
        .execute(&owner)
        .await
        .unwrap();
    let (entity, _) = drafted(&owner, &actor).await[0];
    let rt = console_platform_test_support::runtime_role_pool(&owner).await;
    let onboarding = PgOnboardingStore::new(rt);
    let founder = OnboardingActor {
        org: actor.org,
        user: actor.user,
        roles: vec!["SUPER_ADMIN".into()],
        trace: TraceContext::generate(),
    };
    let terms: String = sqlx::query_scalar(
        "INSERT INTO terms_documents (version, body, published_at) \
         VALUES ('draft-go-live', 'Test terms', now() - interval '1 day') RETURNING sha256",
    )
    .fetch_one(&owner)
    .await
    .unwrap();
    onboarding
        .accept_terms(&founder, "draft-go-live".into(), terms)
        .await
        .unwrap();
    let preview = onboarding.preview(&founder).await.unwrap();
    assert!(preview.blockers.is_empty(), "{:?}", preview.blockers);
    onboarding
        .go_live(&founder, preview.digest, true, true)
        .await
        .unwrap();
    assert!(
        pending(&owner, ENTITY, entity).await,
        "the draft is left to complete"
    );
    let mut full = corporation("Synthetic 0 Co.", "000211-0006241");
    full.representatives = vec!["Sample Person".into()];
    let refused = revise_entity(&owner, &store, &actor, entity, full)
        .await
        .unwrap_err();
    assert!(
        matches!(&refused, PgEntityError::Refused(r)
            if r.code == "identifier_locked" && r.remedy == Some("request_identifier_correction")),
        "{refused:?}"
    );
    assert!(
        pending(&owner, ENTITY, entity).await,
        "a refusal writes nothing"
    );
}

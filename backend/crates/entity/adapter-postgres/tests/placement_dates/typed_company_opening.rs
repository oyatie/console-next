// SPDX-License-Identifier: LicenseRef-Proprietary
//! A company's opening date typed after its certificate was saved opens the company, and its
//! workplaces with it, on that day: in setup and after a real go-live. Synthetic data.
use super::typed_opening::{hires_from, plant, served};
use super::*;
use console_entity_application::{CreateWorkplace, RegistrationRevision, RegistrationStatusInput};
use console_entity_domain::legal_entity::LegalEntityInput;
use console_entity_domain::registration::RegistrationInput;
use console_kernel_core::TraceContext;
use console_onboarding_adapter_postgres::{OnboardingActor, PgOnboardingStore};
use time::macros::date;

const OPENED: Date = date!(2010 - 03 - 02);

/// The founder accepts the terms and takes the tenant live, as the go-live screen does.
async fn goes_live(owner: &PgPool, actor: &Actor) {
    // rls-arming: ok test fixture makes the founder the tenant's sole ops holder.
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
        .bind(actor.user.as_uuid())
        .execute(owner)
        .await
        .unwrap();
    sqlx::query("TRUNCATE terms_documents CASCADE")
        .execute(owner)
        .await
        .unwrap();
    let terms: String = sqlx::query_scalar(
        "INSERT INTO terms_documents (version, body, published_at) \
         VALUES ('opening-go-live', 'Test terms', now() - interval '1 day') RETURNING sha256",
    )
    .fetch_one(owner)
    .await
    .unwrap();
    let store =
        PgOnboardingStore::new(console_platform_test_support::runtime_role_pool(owner).await);
    let founder = OnboardingActor {
        org: actor.org,
        user: actor.user,
        roles: vec!["SUPER_ADMIN".into()],
        trace: TraceContext::generate(),
    };
    store
        .accept_terms(&founder, "opening-go-live".into(), terms)
        .await
        .unwrap();
    let ready = store.preview(&founder).await.unwrap();
    assert!(ready.blockers.is_empty(), "{:?}", ready.blockers);
    store
        .go_live(&founder, ready.digest, true, true)
        .await
        .unwrap();
}

/// The certificate is saved without its opening date, the date is typed later, one person starts in
/// 2018 and the tenant goes live: people may still be placed from the opening on.
async fn typed_later_opens(owner: &PgPool, company: LegalEntityInput, brn: &str) {
    let (store, actor) = tenant(owner, Uuid::new_v4(), "typed-company-opening").await;
    let entity = store.create_entity(&cmd(&actor), company).await.unwrap();
    let entity = entity.record.id;
    let whole = certificate(brn);
    let part = RegistrationInput {
        opened_on: None,
        ..whole.clone()
    };
    let saved = store
        .create_registration(&cmd(&actor), entity, part)
        .await
        .unwrap()
        .record;
    let create = CreateWorkplace {
        input: plant(Some(OPENED)),
        is_primary: None,
        is_head_office: None,
        default_branch_id: None,
        kind_code: None,
    };
    let by = cmd(&actor);
    let made = store.create_workplace(&by, entity, create, port());
    let id = made.await.unwrap().record.id;
    let w = World {
        store,
        actor,
        entity,
        source: id,
        target: id,
    };
    // The page corrects the first record: it keeps the day that record starts on.
    let first = saved.current.unwrap();
    let correction = RegistrationRevision {
        expected_version: Some(first.version),
        effective_from: Some(first.effective_from.to_string()),
        reason_code: Some("CORRECTION".into()),
        input: RegistrationInput {
            opened_on: Some(OPENED.to_string()),
            ..whole
        },
    };
    let status = RegistrationStatusInput {
        status: Some("CONTINUING".into()),
        ..RegistrationStatusInput::default()
    };
    w.store
        .revise_registration(&cmd(&w.actor), saved.id, correction, status)
        .await
        .unwrap();

    let person = employee(owner, &w.actor).await;
    hire(owner, &w.actor, person, w.target, date!(2018 - 05 - 01))
        .await
        .unwrap();
    assert_eq!(served(&w).await.2, Some(OPENED), "in setup");
    goes_live(owner, &w.actor).await;
    assert_eq!(served(&w).await.2, Some(OPENED), "after go-live");
    hires_from(owner, &w, OPENED).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_individuals_opening_date_typed_later_opens_the_company(owner: PgPool) {
    let company = LegalEntityInput {
        biz_kind: Some("INDIVIDUAL".into()),
        name: Some("Sole Trader".into()),
        ..LegalEntityInput::default()
    };
    typed_later_opens(&owner, company, "000-01-00007").await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_corporations_opening_date_typed_later_opens_it_while_its_founding_date_is_unknown(
    owner: PgPool,
) {
    let company = LegalEntityInput {
        incorporated_on: None,
        ..corporation("Undated Corp", "000211-0006241")
    };
    typed_later_opens(&owner, company, "000-81-00009").await;
}

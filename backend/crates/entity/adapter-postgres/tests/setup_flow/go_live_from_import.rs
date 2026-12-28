// SPDX-License-Identifier: LicenseRef-Proprietary
//! A tenant built by the roster import goes live after one backfill: each legal entity's
//! business registration. Everything else the import drafted is confirmed by the registration
//! or by go-live itself; the only other step is accepting the terms. Synthetic data.
use super::*;
use console_entity_adapter_postgres::{Draft, PgEntityError, create_drafts_in_tx};
use console_kernel_core::TraceContext;
use console_onboarding_adapter_postgres::{OnboardingActor, PgOnboardingStore};

/// Two legal entities with two workplaces each, as the import drafts them: `(entity, [workplace; 2])`.
pub(super) async fn drafted(
    owner: &PgPool,
    actor: &console_entity_application::Actor,
) -> Vec<(Uuid, [Uuid; 2])> {
    let made: Vec<(Uuid, [Uuid; 2])> = (0..2)
        .map(|_| (Uuid::new_v4(), [Uuid::new_v4(), Uuid::new_v4()]))
        .collect();
    let draft = |id, name: String| Draft {
        id,
        name,
        opened: None,
        opened_on: None,
    };
    let entities: Vec<Draft> = (made.iter().enumerate())
        .map(|(n, (e, _))| draft(*e, format!("Synthetic {n} Co.")))
        .collect();
    let workplaces: Vec<(Uuid, Draft)> = (made.iter().enumerate())
        .flat_map(|(n, (e, w))| {
            [
                (*e, draft(w[0], format!("Head office {n}"))),
                (*e, draft(w[1], format!("Plant {n}"))),
            ]
        })
        .collect();
    let (port, by) = (port(), cmd(actor));
    let rt = console_platform_test_support::runtime_role_pool(owner).await;
    console_platform_db::with_audits::<_, _, PgEntityError>(&rt, actor.org, move |tx| {
        Box::pin(async move {
            let events =
                create_drafts_in_tx(tx, &by, (&entities, &workplaces), port.as_ref()).await?;
            Ok(((), events))
        })
    })
    .await
    .unwrap();
    made
}

/// A department of synthetic people placed at `workplace` of `entity`, as the import places them.
async fn staffed(
    owner: &PgPool,
    actor: &console_entity_application::Actor,
    (entity, workplace): (Uuid, Uuid),
    row: i32,
) {
    let unit = Uuid::new_v4();
    sqlx::query(
        "WITH u AS (INSERT INTO org_units (org_id, id) VALUES ($1, $2) RETURNING id) \
         INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, \
           payload_digest, attributes, receipt) SELECT $1, id, 1, gen_random_uuid(), $3, \
           decode(repeat('ab', 32), 'hex'), jsonb_build_object('kind', 'department', 'status', \
           'active', 'name', 'Team ' || $4::text), '{}' FROM u",
    )
    .bind(ORG_A)
    .bind(unit)
    .bind(*actor.user.as_uuid())
    .bind(row)
    .execute(owner)
    .await
    .unwrap();
    sqlx::query(
        "WITH e AS (INSERT INTO employees (org_id, company, name, source_filename, source_sheet, \
           source_row, source_key, employment_status, hire_on, org_unit_id) \
           VALUES ($1, 'Synthetic Co.', 'Person ' || $5::text, 'roster.xlsx', 'People', $5, \
             'roster-' || $5::text, 'ACTIVE', DATE '2026-01-02', $4) RETURNING id) \
         INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
           valid_from, cause, actor_id, command_id) \
         SELECT $1, id, $2, $3, DATE '2026-01-02', 'SETUP_BIND', $6, gen_random_uuid() FROM e",
    )
    .bind(ORG_A)
    .bind(entity)
    .bind(workplace)
    .bind(unit)
    .bind(row)
    .bind(*actor.user.as_uuid())
    .execute(owner)
    .await
    .unwrap();
}

/// Every line the preview lists, blockers and warnings.
fn codes(p: &console_onboarding_domain::Preview) -> Vec<&'static str> {
    p.blockers
        .iter()
        .chain(&p.warnings)
        .map(|b| b.code)
        .collect()
}

fn blockers(p: &console_onboarding_domain::Preview) -> Vec<&'static str> {
    p.blockers.iter().map(|b| b.code).collect()
}

/// The owner's go-live: import, one registration per legal entity, accept the terms, go live. Afterwards nothing the import drafted still awaits confirmation.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_imported_tenant_goes_live_after_one_registration_per_legal_entity(owner: PgPool) {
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
    let made = drafted(&owner, &actor).await;
    let mut row = 0;
    for (entity, workplaces) in &made {
        for workplace in workplaces {
            row += 1;
            staffed(&owner, &actor, (*entity, *workplace), row).await;
        }
    }
    let rt = console_platform_test_support::runtime_role_pool(&owner).await;
    let onboarding = PgOnboardingStore::new(rt);
    let founder = OnboardingActor {
        org: actor.org,
        user: actor.user,
        roles: vec!["SUPER_ADMIN".into()],
        trace: TraceContext::generate(),
    };
    let before = onboarding.preview(&founder).await.unwrap();
    let first = codes(&before);
    assert!(first.contains(&"entity_without_registration"), "{first:?}");
    // Listed, never held: a missing registration is asked for where it is used.
    assert_eq!(blockers(&before), ["terms_not_accepted"]);

    // The one backfill: a registration per legal entity, as its certificate reads.
    for ((entity, _), brn) in made.iter().zip(["000-81-00009", "000-81-00014"]) {
        store
            .create_registration(&cmd(&actor), *entity, certificate(brn))
            .await
            .unwrap();
    }
    let ready = onboarding.preview(&founder).await.unwrap();
    assert!(!codes(&ready).contains(&"entity_without_registration"));
    assert_eq!(blockers(&ready), ["terms_not_accepted"]);

    let terms: String = sqlx::query_scalar(
        "INSERT INTO terms_documents (version, body, published_at) \
         VALUES ('import-go-live', 'Test terms', now() - interval '1 day') RETURNING sha256",
    )
    .fetch_one(&owner)
    .await
    .unwrap();
    onboarding
        .accept_terms(&founder, "import-go-live".into(), terms)
        .await
        .unwrap();
    let accepted = onboarding.preview(&founder).await.unwrap();
    assert!(accepted.blockers.is_empty(), "{:?}", accepted.blockers);
    onboarding
        .go_live(&founder, accepted.digest, true, true)
        .await
        .unwrap();
    let drafts: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM legal_entities WHERE org_id = $1 AND needs_confirmation) \
              + (SELECT count(*) FROM workplaces WHERE org_id = $1 AND needs_confirmation)",
    )
    .bind(ORG_A)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(drafts, 0);
    revised(&owner, &store, &actor, made[0].1[1]).await.unwrap();
}

/// A legal entity whose registration number leaves its kind open (class 82) does not hold go-live
/// once it has its registration: the kind is asked where it matters later, not here.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_registration_whose_number_leaves_the_kind_open_does_not_hold_go_live(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    // rls-arming: ok test fixture makes the founder the tenant's sole ops holder.
    sqlx::query("UPDATE users SET is_tenant_ops = true WHERE id = $1")
        .bind(actor.user.as_uuid())
        .execute(&owner)
        .await
        .unwrap();
    let made = drafted(&owner, &actor).await;
    for ((entity, _), brn) in made.iter().zip(["000-82-00006", "000-81-00014"]) {
        store
            .create_registration(&cmd(&actor), *entity, certificate(brn))
            .await
            .unwrap();
    }
    let rt = console_platform_test_support::runtime_role_pool(&owner).await;
    let founder = OnboardingActor {
        org: actor.org,
        user: actor.user,
        roles: vec!["SUPER_ADMIN".into()],
        trace: TraceContext::generate(),
    };
    let preview = PgOnboardingStore::new(rt).preview(&founder).await.unwrap();
    let listed = codes(&preview);
    assert!(!listed.contains(&"entity_needs_confirmation"), "{listed:?}");
}

/// A full edit of an imported workplace: its name, address and opening date, as its sheet sends them.
pub(super) async fn revised(
    owner: &PgPool,
    store: &console_entity_adapter_postgres::PgEntityStore,
    actor: &console_entity_application::Actor,
    workplace: Uuid,
) -> Result<(), PgEntityError> {
    let (version, from): (i32, time::Date) = sqlx::query_as(
        "SELECT version, effective_from FROM workplace_revisions WHERE workplace_id = $1 \
         ORDER BY version DESC LIMIT 1",
    )
    .bind(workplace)
    .fetch_one(owner)
    .await
    .unwrap();
    let input = console_entity_domain::workplace::WorkplaceInput {
        name: Some("Plant".into()),
        address: Some(address("Teheran-ro 152")),
        opened_on: Some("2020-03-02".into()),
        status: Some("CONTINUING".into()),
        ..Default::default()
    };
    let rev = console_entity_application::WorkplaceRevision {
        expected_version: Some(version),
        effective_from: Some(from.to_string()),
        reason_code: Some("ENTRY_CORRECTION".into()),
        input,
    };
    store
        .revise_workplace(&cmd(actor), workplace, rev, port())
        .await
        .map(drop)
}

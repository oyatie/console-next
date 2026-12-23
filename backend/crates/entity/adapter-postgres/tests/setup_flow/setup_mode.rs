// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup mode: a rename as entered, and a legal entity or workplace added by its name alone.
use super::*;

/// What the setup form sends for a rename (no date, no reason asked): the record's own date and
/// `ENTRY_CORRECTION`. It is accepted on a record that already has a revision, and each new name
/// holds at once on the same date.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_rename_as_entered_keeps_the_record_date_and_takes_the_new_name(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let entity = store
        .create_entity(&cmd(&actor), corporation(ENTITY_NAME, "000211-0006241"))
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
    let created = store
        .create_workplace(
            &cmd(&actor),
            entity,
            workplace_from(reg, "First Site"),
            port(),
        )
        .await
        .unwrap()
        .record;
    let first = created.current.unwrap();
    let mut version = first.version;
    for name in ["Second Site", "Third Site"] {
        let mut input = workplace_from(reg, name).input;
        input.status = Some("CONTINUING".into());
        let saved = store
            .revise_workplace(
                &cmd(&actor),
                created.id,
                console_entity_application::WorkplaceRevision {
                    expected_version: Some(version),
                    effective_from: Some(first.effective_from.to_string()),
                    reason_code: Some("ENTRY_CORRECTION".into()),
                    input,
                },
                port(),
            )
            .await
            .unwrap()
            .record
            .current
            .unwrap();
        assert_eq!(
            (saved.name.as_str(), saved.effective_from, saved.version),
            (name, first.effective_from, version + 1)
        );
        version = saved.version;
    }
}

/// In setup a workplace is created from its name alone, as the roster import drafts one: a draft
/// with the branch any workplace gets, its other details asked before go-live.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_workplace_is_created_from_its_name_alone(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let entity = store
        .create_entity(&cmd(&actor), corporation(ENTITY_NAME, "000211-0006241"))
        .await
        .unwrap()
        .record
        .id;
    let named = console_entity_application::CreateWorkplace {
        input: console_entity_domain::workplace::WorkplaceInput {
            name: Some(" Plant ".into()),
            ..Default::default()
        },
        is_primary: None,
        is_head_office: None,
        default_branch_id: None,
        kind_code: None,
    };
    let saved = store
        .create_workplace(&cmd(&actor), entity, named, port())
        .await
        .unwrap();
    let (draft, branch): (bool, Option<Uuid>) = sqlx::query_as(
        "SELECT needs_confirmation, default_branch_id FROM workplaces WHERE id = $1",
    )
    .bind(saved.record.id)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert!(draft && branch.is_some());
    assert_eq!(saved.record.current.unwrap().name, "Plant");
}

/// In setup a legal entity is registered from its name alone: a draft whose other details (kind,
/// representative, registration number, head office) are completed on its record.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_legal_entity_is_created_from_its_name_alone(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let named = console_entity_domain::legal_entity::LegalEntityInput {
        name: Some("Synthetic Named Co.".into()),
        ..Default::default()
    };
    let saved = store.create_entity(&cmd(&actor), named).await.unwrap();
    let draft: bool =
        sqlx::query_scalar("SELECT needs_confirmation FROM legal_entities WHERE id = $1")
            .bind(saved.record.id)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert!(draft);
    assert_eq!(saved.record.current.unwrap().name, "Synthetic Named Co.");
}

/// After go-live a legal entity is registered with its details: the name alone is refused, and
/// nothing is written.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_a_legal_entity_is_not_created_from_its_name_alone(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    set_operating(&owner, ORG_A).await;
    let named = console_entity_domain::legal_entity::LegalEntityInput {
        name: Some("Synthetic Named Co.".into()),
        ..Default::default()
    };
    let refused = store.create_entity(&cmd(&actor), named).await.unwrap_err();
    assert!(
        matches!(&refused, console_entity_adapter_postgres::PgEntityError::Refused(r) if r.fields.iter().any(|f| f.code == "required")),
        "{refused:?}"
    );
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM legal_entities WHERE org_id = $1")
        .bind(ORG_A)
        .fetch_one(&owner)
        .await
        .unwrap();
    assert_eq!(rows, 0);
}

/// In setup a workplace is created with what was answered: its address, opening date and where
/// withholding is filed are kept, the social insurance answer not given is recorded as none, and
/// the workplace awaits confirmation in the draft shape. After go-live the same answers are refused
/// for the one missing, and nothing is written.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn in_setup_a_workplace_keeps_what_was_answered_and_leaves_the_rest_not_entered(
    owner: PgPool,
) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let entity = store
        .create_entity(&cmd(&actor), corporation(ENTITY_NAME, "000211-0006241"))
        .await
        .unwrap()
        .record
        .id;
    let answered = |name: &str| console_entity_application::CreateWorkplace {
        input: console_entity_domain::workplace::WorkplaceInput {
            name: Some(name.into()),
            reg_mode: Some("LATER".into()),
            address: Some(address("서울특별시 강남구 테헤란로 152")),
            opened_on: Some("2026-09-01".into()),
            withholding_mode: Some("OWN_INDEPENDENT_ACCOUNTS".into()),
            ..Default::default()
        },
        is_primary: None,
        is_head_office: None,
        default_branch_id: None,
        kind_code: None,
    };
    let saved = store
        .create_workplace(&cmd(&actor), entity, answered("Plant"), port())
        .await
        .unwrap()
        .record;
    let (pending, relations, mode, road, opened, withholding): (bool, i64, String, String, Option<time::Date>, Option<String>) =
        sqlx::query_as(
            "SELECT w.needs_confirmation, \
               (SELECT count(*) FROM workplace_insurance_revisions i WHERE i.workplace_id = w.id), \
               r.change_mode, a.road_addr_part1, r.opened_on, r.withholding_mode \
             FROM workplaces w JOIN workplace_revisions r ON r.workplace_id = w.id AND r.version = 1 \
             JOIN entity_addresses a ON a.id = r.address_id WHERE w.id = $1",
        )
        .bind(saved.id)
        .fetch_one(&owner)
        .await
        .unwrap();
    assert!(pending);
    assert_eq!(relations, 0);
    assert_eq!(mode, "MIGRATION");
    assert_eq!(road, "서울특별시 강남구 테헤란로 152");
    assert_eq!(opened.map(|d| d.to_string()).as_deref(), Some("2026-09-01"));
    assert_eq!(withholding.as_deref(), Some("OWN_INDEPENDENT_ACCOUNTS"));

    set_operating(&owner, ORG_A).await;
    let refused = store
        .create_workplace(&cmd(&actor), entity, answered("Depot"), port())
        .await
        .unwrap_err();
    assert!(
        code(refused)
            .1
            .contains(&("insurance".to_owned(), "required")),
        "after go-live every answer is required"
    );
    let depots: i64 =
        sqlx::query_scalar("SELECT count(*) FROM workplace_revisions WHERE name = 'Depot'")
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(depots, 0);
}

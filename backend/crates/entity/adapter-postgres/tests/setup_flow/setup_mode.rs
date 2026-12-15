// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup mode: a rename as entered.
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

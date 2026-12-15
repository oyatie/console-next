// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup mode: a rename as entered, and everyone with no legal entity placed in one call.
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

/// The go-live blocker's fix: everyone current with no legal entity is placed at one legal entity
/// in a single call, at its primary workplace when none is named, each from their own hire date.
/// Someone already placed is left as they are, and a second call places nobody.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_call_places_everyone_with_no_legal_entity_from_their_own_hire_date(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, [(head, _), (plant, unit)]) = two_workplaces(&store, &actor).await;
    let placed = person(&owner, &store, &actor, (entity, plant, unit), "placed").await;
    let mut waiting = Vec::new();
    for (row, hire) in [(1, "2026-01-02"), (2, "2026-02-01")] {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, \
               source_key, employment_status, hire_on) \
             VALUES ($1, 'Unknown Co', $2, 'fixture.xlsx', 'Roster', $3, $2, 'ACTIVE', $4::date) RETURNING id",
        )
        .bind(ORG_A)
        .bind(format!("Waiting {row}"))
        .bind(row)
        .bind(hire)
        .fetch_one(&owner)
        .await
        .unwrap();
        waiting.push((id, hire));
    }
    let missing = store
        .assign_entity(
            &cmd(&actor),
            AssignEntity {
                legal_entity_id: None,
                workplace_id: None,
            },
        )
        .await
        .unwrap_err();
    let (_, fields, _) = code(missing);
    assert_eq!(fields, [("legal_entity_id".to_owned(), "required")]);
    let assign = AssignEntity {
        legal_entity_id: Some(entity),
        workplace_id: None,
    };
    assert_eq!(
        store
            .assign_entity(&cmd(&actor), assign.clone())
            .await
            .unwrap(),
        2
    );
    for (id, hire) in waiting {
        let row: (Uuid, Uuid, String, String) = sqlx::query_as(
            "SELECT legal_entity_id, workplace_id, valid_from::text, cause FROM employment_assignments \
             WHERE employee_id = $1 AND superseded_at IS NULL",
        )
        .bind(id)
        .fetch_one(&owner)
        .await
        .unwrap();
        assert_eq!(
            row,
            (entity, head, hire.to_owned(), "SETUP_BIND".to_owned())
        );
    }
    let untouched: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employment_assignments WHERE employee_id = $1")
            .bind(placed)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(untouched, 1);
    assert_eq!(store.assign_entity(&cmd(&actor), assign).await.unwrap(), 0);
}

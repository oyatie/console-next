// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup mode: everyone with no legal entity placed in one call.
use super::*;

/// Someone employed today with no legal entity: `hire` (`None`: a month ahead, not yet employed)
/// in org unit `unit`.
pub(super) async fn unplaced(
    owner: &PgPool,
    row: i32,
    hire: Option<&str>,
    unit: Option<Uuid>,
) -> Uuid {
    sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, \
           source_key, employment_status, hire_on, org_unit_id) \
         VALUES ($1, 'Unknown Co', $2, 'fixture.xlsx', 'Roster', $3, $2, 'ACTIVE', \
           COALESCE($4::date, CURRENT_DATE + 30), $5) RETURNING id",
    )
    .bind(ORG_A)
    .bind(format!("Waiting {row}"))
    .bind(row)
    .bind(hire)
    .bind(unit)
    .fetch_one(owner)
    .await
    .unwrap()
}

/// A second legal entity with one workplace, "Branch": its id, the workplace's and its unit's.
async fn second_entity(
    store: &console_entity_adapter_postgres::PgEntityStore,
    actor: &console_entity_application::Actor,
) -> (Uuid, Uuid, Uuid) {
    let other = store
        .create_entity(&cmd(actor), corporation("Second Corp", "000211-0123459"))
        .await
        .unwrap()
        .record
        .id;
    let reg = store
        .create_registration(&cmd(actor), other, certificate("000-81-00014"))
        .await
        .unwrap()
        .record
        .id;
    let branch = store
        .create_workplace(&cmd(actor), other, workplace_from(reg, "Branch"), port())
        .await
        .unwrap()
        .record;
    (other, branch.id, branch.org_unit_id.unwrap())
}

/// The go-live blocker's one-click fix places exactly the people it counts, whichever legal entity
/// is chosen: everyone employed today with no legal entity, at their own department's legal entity
/// and workplace (someone whose department names none: the chosen one's primary workplace), from
/// their own hire date, under the click's command id. Someone not yet hired is left alone.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn one_call_places_everyone_employed_with_no_legal_entity_where_their_department_is(
    owner: PgPool,
) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, [(head, _), (plant, unit)]) = two_workplaces(&store, &actor).await;
    let placed = person(&owner, &store, &actor, (entity, plant, unit), "placed").await;
    let (other, branch, other_unit) = second_entity(&store, &actor).await;
    let at_head = unplaced(&owner, 1, Some("2026-01-02"), None).await;
    let at_plant = unplaced(&owner, 2, Some("2026-02-01"), Some(unit)).await;
    let elsewhere = unplaced(&owner, 3, Some("2026-01-05"), Some(other_unit)).await;
    let pending = unplaced(&owner, 4, None, None).await;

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
    let click = cmd(&actor);
    assert_eq!(
        store.assign_entity(&click, assign.clone()).await.unwrap(),
        3
    );
    for (id, entity, workplace, hire) in [
        (at_head, entity, head, "2026-01-02"),
        (at_plant, entity, plant, "2026-02-01"),
        (elsewhere, other, branch, "2026-01-05"),
    ] {
        let row: (Uuid, Uuid, String, String, Uuid) = sqlx::query_as(
            "SELECT legal_entity_id, workplace_id, valid_from::text, cause, command_id \
             FROM employment_assignments WHERE employee_id = $1 AND superseded_at IS NULL",
        )
        .bind(id)
        .fetch_one(&owner)
        .await
        .unwrap();
        assert_eq!(
            row,
            (
                entity,
                workplace,
                hire.to_owned(),
                "SETUP_BIND".to_owned(),
                click.command_id.unwrap()
            )
        );
    }
    for id in [pending] {
        let rows: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM employment_assignments WHERE employee_id = $1",
        )
        .bind(id)
        .fetch_one(&owner)
        .await
        .unwrap();
        assert_eq!(rows, 0);
    }
    let untouched: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employment_assignments WHERE employee_id = $1")
            .bind(placed)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(untouched, 1);
    let mut audited: Vec<Uuid> = sqlx::query_scalar(
        "SELECT jsonb_array_elements_text(after_snap -> 'employees')::uuid FROM audit_events \
         WHERE org_id = $1 AND action = 'employment_assignment.assign_entity'",
    )
    .bind(ORG_A)
    .fetch_all(&owner)
    .await
    .unwrap();
    audited.sort();
    let mut expected = vec![at_head, at_plant, elsewhere];
    expected.sort();
    assert_eq!(audited, expected);
    assert_eq!(store.assign_entity(&cmd(&actor), assign).await.unwrap(), 0);
}

/// After go-live the one-click fix is closed: placing people is a governed hire then, and its
/// button counts nobody.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn after_go_live_the_one_call_assign_is_refused(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, _) = two_workplaces(&store, &actor).await;
    unplaced(&owner, 1, Some("2026-01-02"), None).await;
    sqlx::query("UPDATE tenant_phase SET phase = 'OPERATING' WHERE org_id = $1")
        .bind(ORG_A)
        .execute(&owner)
        .await
        .unwrap();
    let shown = store
        .assign_entity_count(&actor, Some(entity))
        .await
        .unwrap();
    assert_eq!(shown, 0);
    let refused = store
        .assign_entity(
            &cmd(&actor),
            AssignEntity {
                legal_entity_id: Some(entity),
                workplace_id: None,
            },
        )
        .await
        .unwrap_err();
    assert_eq!(code(refused).0, "setup_only");
}

/// A rehire whose earlier assignment ended before the new hire date is placed again from that
/// date; the ended row stays as history.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_rehire_whose_earlier_assignment_ended_is_placed_again_from_the_new_hire_date(
    owner: PgPool,
) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, [(head, _), _]) = two_workplaces(&store, &actor).await;
    let back = unplaced(&owner, 1, Some("2026-03-02"), None).await;
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
           valid_from, valid_to, cause, actor_id, command_id) \
         VALUES ($1, $2, $3, $4, DATE '2026-01-10', DATE '2026-02-10', 'SETUP_BIND', $5, \
           gen_random_uuid())",
    )
    .bind(ORG_A)
    .bind(back)
    .bind(entity)
    .bind(head)
    .bind(*actor.user.as_uuid())
    .execute(&owner)
    .await
    .unwrap();
    let assign = AssignEntity {
        legal_entity_id: Some(entity),
        workplace_id: None,
    };
    assert_eq!(store.assign_entity(&cmd(&actor), assign).await.unwrap(), 1);
    let starts: Vec<String> = sqlx::query_scalar(
        "SELECT valid_from::text FROM employment_assignments \
         WHERE employee_id = $1 AND superseded_at IS NULL ORDER BY valid_from",
    )
    .bind(back)
    .fetch_all(&owner)
    .await
    .unwrap();
    assert_eq!(starts, ["2026-01-10", "2026-03-02"]);
}

/// The people the go-live blocker counts: employed today with no legal entity.
pub(super) async fn without_entity(owner: &PgPool) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM employees e WHERE e.org_id = $1 AND e.merged_into_employee_id IS NULL \
           AND entity_employed_on(entity_today(), e.hire_on, e.exit_on, e.employment_status) \
           AND NOT EXISTS (SELECT 1 FROM employment_resolved_assignments r \
             WHERE r.org_id = e.org_id AND r.employee_id = e.id AND r.legal_entity_id IS NOT NULL)",
    )
    .bind(ORG_A)
    .fetch_one(owner)
    .await
    .unwrap()
}

/// Two legal entities, one with people to place and one with its people placed: the click places
/// exactly the count the button shows, even when the chosen legal entity has nobody to place.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn whichever_legal_entity_is_chosen_the_click_places_the_count_it_shows(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, [_, (plant, unit)]) = two_workplaces(&store, &actor).await;
    let (other, branch, branch_unit) = second_entity(&store, &actor).await;
    person(
        &owner,
        &store,
        &actor,
        (other, branch, branch_unit),
        "placed",
    )
    .await;
    let waiting = [
        unplaced(&owner, 1, Some("2026-01-02"), Some(unit)).await,
        unplaced(&owner, 2, Some("2026-01-03"), Some(unit)).await,
    ];
    assert_eq!(without_entity(&owner).await, 2);
    let shown = store
        .assign_entity_count(&actor, Some(other))
        .await
        .unwrap();
    assert_eq!(shown, 2);
    let assign = AssignEntity {
        legal_entity_id: Some(other),
        workplace_id: None,
    };
    assert_eq!(
        store.assign_entity(&cmd(&actor), assign).await.unwrap(),
        shown
    );
    assert_eq!(without_entity(&owner).await, 0);
    for id in waiting {
        let at: (Uuid, Uuid) = sqlx::query_as(
            "SELECT legal_entity_id, workplace_id FROM employment_assignments \
             WHERE employee_id = $1 AND superseded_at IS NULL",
        )
        .bind(id)
        .fetch_one(&owner)
        .await
        .unwrap();
        assert_eq!(at, (entity, plant));
    }
}

/// A department placed in a legal entity with no workplace of its own: in a legal entity with one
/// open workplace, its people go there; in one with several, they are left, never guessed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_with_no_workplace_takes_its_legal_entitys_only_workplace_and_never_guesses(
    owner: PgPool,
) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, _) = two_workplaces(&store, &actor).await;
    let (other, branch, _) = second_entity(&store, &actor).await;
    let mut people = Vec::new();
    for (row, at) in [(1, entity), (2, other)] {
        let unit = Uuid::new_v4();
        sqlx::query(
            "WITH u AS (INSERT INTO org_units (org_id, id) VALUES ($1, $2) RETURNING id), \
             r AS (INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, \
               actor_id, payload_digest, attributes, receipt) SELECT $1, id, 1, gen_random_uuid(), \
               $4, decode(repeat('ab', 32), 'hex'), jsonb_build_object('kind', 'department', \
               'name', 'Team ' || $5::text), '{}' FROM u) \
             INSERT INTO org_unit_placements (org_id, org_unit_id, legal_entity_id, valid_from, \
               change_mode, actor_id, command_id) \
             SELECT $1, id, $3, DATE '2026-01-01', 'SETUP', $4, gen_random_uuid() FROM u",
        )
        .bind(ORG_A)
        .bind(unit)
        .bind(at)
        .bind(*actor.user.as_uuid())
        .bind(row)
        .execute(&owner)
        .await
        .unwrap();
        people.push(unplaced(&owner, row, Some("2026-01-02"), Some(unit)).await);
    }
    let assign = AssignEntity {
        legal_entity_id: Some(entity),
        workplace_id: None,
    };
    // The button promises only whom the click places; the one left stays on the blocker.
    let shown = store
        .assign_entity_count(&actor, Some(entity))
        .await
        .unwrap();
    assert_eq!(shown, 1);
    assert_eq!(
        store.assign_entity(&cmd(&actor), assign).await.unwrap(),
        shown
    );
    assert_eq!(without_entity(&owner).await, 1);
    let at: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "SELECT employee_id, legal_entity_id, workplace_id FROM employment_assignments \
         WHERE employee_id = ANY($1) AND superseded_at IS NULL",
    )
    .bind(&people)
    .fetch_all(&owner)
    .await
    .unwrap();
    assert_eq!(at, [(people[1], other, branch)]);
}

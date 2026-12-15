// SPDX-License-Identifier: LicenseRef-Proprietary
//! The one-click assign's count against what it places: after go-live, and with a legal entity
//! chosen that has no open workplace.
use super::assign_entity::{unplaced, without_entity};
use super::*;

/// A chosen legal entity with no open workplace places nobody itself, but the click still places
/// the people their department decides: exactly the count the button shows.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_chosen_legal_entity_with_no_open_workplace_places_whom_their_department_decides(
    owner: PgPool,
) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, [_, (plant, unit)]) = two_workplaces(&store, &actor).await;
    let empty = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO legal_entities (org_id, id, needs_confirmation, created_change_mode) \
         VALUES ($1, $2, true, 'MIGRATION')",
    )
    .bind(ORG_A)
    .bind(empty)
    .execute(&owner)
    .await
    .unwrap();
    let by_department = unplaced(&owner, 1, Some("2026-01-02"), Some(unit)).await;
    unplaced(&owner, 2, Some("2026-01-03"), None).await;
    let shown = store
        .assign_entity_count(&actor, Some(empty))
        .await
        .unwrap();
    assert_eq!(shown, 1);
    let assign = AssignEntity {
        legal_entity_id: Some(empty),
        workplace_id: None,
    };
    assert_eq!(
        store.assign_entity(&cmd(&actor), assign).await.unwrap(),
        shown
    );
    assert_eq!(without_entity(&owner).await, 1);
    let at: (Uuid, Uuid) = sqlx::query_as(
        "SELECT legal_entity_id, workplace_id FROM employment_assignments \
         WHERE employee_id = $1 AND superseded_at IS NULL",
    )
    .bind(by_department)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(at, (entity, plant));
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

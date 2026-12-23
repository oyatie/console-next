// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup mode: the one-call placement starts at each hire date where nobody entered the
//! workplace's opening date (the add sheet records the day it was saved for a blank one).
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_one_call_places_from_the_hire_date_where_nobody_entered_the_opening(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let saved: String = sqlx::query_scalar("SELECT entity_today()::text")
        .fetch_one(&owner)
        .await
        .unwrap();
    let entity = store
        .create_entity(&cmd(&actor), corporation("Opening Corp", "000211-0006241"))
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
    let mut input = workplace_from(reg, "Saved Today");
    input.input.opened_on = Some(saved);
    let workplace = store
        .create_workplace(&cmd(&actor), entity, input, port())
        .await
        .unwrap()
        .record
        .id;
    let person = super::assign_entity::unplaced(&owner, 1, Some("2024-09-01"), None).await;
    let assign = AssignEntity {
        legal_entity_id: Some(entity),
        workplace_id: Some(workplace),
    };
    assert_eq!(store.assign_entity(&cmd(&actor), assign).await.unwrap(), 1);
    let from: String = sqlx::query_scalar(
        "SELECT valid_from::text FROM employment_assignments \
         WHERE employee_id = $1 AND superseded_at IS NULL",
    )
    .bind(person)
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(from, "2024-09-01");
}

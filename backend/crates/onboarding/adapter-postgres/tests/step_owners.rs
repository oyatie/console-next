// SPDX-License-Identifier: LicenseRef-Proprietary
//! Setup step owner assignment supports assign, reassign, and clear through `console_rt`.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use sqlx::PgPool;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn step_owner_assign_reassign_and_clear(owner: PgPool) {
    let (store, admin) = common::tenant(&owner).await;
    let first_owner = common::hr(&owner, &admin).await;
    let second_owner = console_platform_test_support::seed_active_user(
        &owner,
        *admin.org.as_uuid(),
        "SUPER_ADMIN",
        "Second Owner",
    )
    .await;

    let assigned = store
        .set_step_owner(&admin, "employees", Some(*first_owner.user.as_uuid()))
        .await
        .unwrap();
    assert_eq!(assigned.step_key, "employees");
    assert_eq!(
        assigned.owner.as_ref().map(|o| o.user_id.as_str()),
        Some(first_owner.user.as_uuid().to_string().as_str())
    );
    let checklist = store.checklist(&admin).await.unwrap();
    let step = checklist
        .steps
        .iter()
        .find(|step| step.key == "employees")
        .unwrap();
    assert_eq!(
        step.owner.as_ref().map(|o| o.user_id.as_str()),
        Some(first_owner.user.as_uuid().to_string().as_str())
    );

    let reassigned = store
        .set_step_owner(&admin, "employees", Some(*second_owner.as_uuid()))
        .await
        .unwrap();
    assert_eq!(
        reassigned.owner.as_ref().map(|o| o.user_id.as_str()),
        Some(second_owner.as_uuid().to_string().as_str())
    );
    let stored_owner: Option<uuid::Uuid> = sqlx::query_scalar(
        "SELECT owner_user_id FROM tenant_setup_step_owners WHERE org_id = $1 AND step_key = 'employees'",
    )
    .bind(admin.org.as_uuid())
    .fetch_optional(&owner)
    .await
    .unwrap();
    assert_eq!(stored_owner, Some(*second_owner.as_uuid()));

    let cleared = store
        .set_step_owner(&admin, "employees", None)
        .await
        .unwrap();
    assert!(cleared.owner.is_none());
    let checklist_after = store.checklist(&admin).await.unwrap();
    let step_after = checklist_after
        .steps
        .iter()
        .find(|step| step.key == "employees")
        .unwrap();
    assert!(step_after.owner.is_none());
    let remaining: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM tenant_setup_step_owners WHERE org_id = $1 AND step_key = 'employees'",
    )
    .bind(admin.org.as_uuid())
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(remaining, 0);
}

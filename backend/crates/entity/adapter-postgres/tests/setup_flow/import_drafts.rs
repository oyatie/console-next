// SPDX-License-Identifier: LicenseRef-Proprietary
//! What the roster import drafted can be completed and changed later: a registration number
//! whose class allows several kinds never asks a reason in setup, and a copy of a drafted
//! workplace's revision keeps the import's form. Synthetic data.
use super::go_live_from_import::{drafted, revised};
use super::*;

/// A registration number of a class with several possible kinds (82: a non-profit corporation or
/// an organisation with an ID number) is taken in setup with no reason; the kind is left open.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_imported_legal_entity_takes_an_ambiguous_number_with_no_reason(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (entity, _) = drafted(&owner, &actor).await[0];
    store
        .create_registration(&cmd(&actor), entity, certificate("000-82-00006"))
        .await
        .unwrap();
    let kind: Option<String> =
        sqlx::query_scalar("SELECT biz_kind FROM legal_entities WHERE id = $1")
            .bind(entity)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert_eq!(kind, None);
}

/// Closing a workplace the import drafted copies its revision, which has no address yet: the
/// copy keeps the import's form instead of failing the completeness rule.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_imported_workplace_closes_although_its_revision_has_no_address(owner: PgPool) {
    let (_, actor) = tenant(&owner, ORG_A, "A").await;
    let (_, [_, plant]) = drafted(&owner, &actor).await[0];
    let rt = console_platform_test_support::runtime_role_pool(&owner).await;
    let mut tx = rt.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org', $1, true)")
        .bind(ORG_A.to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let closed_on = time::OffsetDateTime::now_utc().date();
    console_entity_adapter_postgres::close_workplace_in_tx(
        &mut tx,
        actor.user,
        Uuid::new_v4(),
        plant,
        closed_on,
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

/// A workplace drafted before the import gave each one its branch is completed by its first full
/// edit: the edit gives it the branch the org screens give a workplace.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_imported_workplace_without_a_branch_takes_one_on_its_first_edit(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (_, [_, plant]) = drafted(&owner, &actor).await[0];
    sqlx::query("UPDATE workplaces SET default_branch_id = NULL WHERE id = $1")
        .bind(plant)
        .execute(&owner)
        .await
        .unwrap();
    revised(&owner, &store, &actor, plant).await.unwrap();
    let branch: Option<Uuid> =
        sqlx::query_scalar("SELECT default_branch_id FROM workplaces WHERE id = $1")
            .bind(plant)
            .fetch_one(&owner)
            .await
            .unwrap();
    assert!(branch.is_some());
}

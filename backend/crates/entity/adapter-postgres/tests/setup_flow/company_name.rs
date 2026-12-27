// SPDX-License-Identifier: LicenseRef-Proprietary
//! The company shown beside a person: their first placement names it.
use super::assign_entity::{second_entity, unplaced};
use super::*;

/// What the import stores as the company of someone it could place nowhere.
pub(super) const UNDECIDED: &str = "법인 미정";

/// The company shown beside `people`, in their order.
pub(super) async fn companies(owner: &PgPool, people: &[Uuid]) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT e.company FROM unnest($1::uuid[]) WITH ORDINALITY p(id, n) \
         JOIN employees e ON e.id = p.id ORDER BY p.n",
    )
    .bind(people)
    .fetch_all(owner)
    .await
    .unwrap()
}

/// People placed before placements named the company are named once, by the migration, in every
/// tenant; someone still placed nowhere and a company text somebody chose stay as they are.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn people_already_placed_are_given_the_name_of_their_legal_entity(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let (_, branch, _) = second_entity(&store, &actor).await;
    let placed = unplaced(&owner, 1, Some("2026-01-02"), None).await;
    let chosen = unplaced(&owner, 2, Some("2026-01-02"), None).await;
    let nowhere = unplaced(&owner, 3, Some("2026-01-02"), None).await;
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
           valid_from, cause, actor_id, command_id) \
         SELECT w.org_id, p.id, w.legal_entity_id, w.id, DATE '2026-01-02', 'SETUP_BIND', $3, \
           gen_random_uuid() FROM workplaces w, unnest($2::uuid[]) p(id) WHERE w.id = $1",
    )
    .bind(branch)
    .bind([placed, chosen])
    .bind(*actor.user.as_uuid())
    .execute(tx.as_mut())
    .await
    .unwrap();
    sqlx::query("UPDATE employees SET company = 'Chosen Co' WHERE id = $1")
        .bind(chosen)
        .execute(tx.as_mut())
        .await
        .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        companies(&owner, &[placed, chosen, nowhere]).await,
        [UNDECIDED, "Chosen Co", UNDECIDED]
    );

    let migration = include_str!(
        "../../../../platform/db/migrations/20261227142500000_company_follows_first_placement.sql"
    );
    let repair = format!("DO $${}", migration.split_once("\nDO $$").unwrap().1);
    sqlx::raw_sql(sqlx::AssertSqlSafe(repair))
        .execute(&owner)
        .await
        .unwrap();
    assert_eq!(
        companies(&owner, &[placed, chosen, nowhere]).await,
        ["Second Corp", "Chosen Co", UNDECIDED]
    );
}

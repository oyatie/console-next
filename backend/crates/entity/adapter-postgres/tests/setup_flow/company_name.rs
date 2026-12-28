// SPDX-License-Identifier: LicenseRef-Proprietary
//! The company shown beside a person: their first placement names it.
use super::assign_entity::{second_entity, unplaced};
use super::*;
use console_entity_application::Revision;
use console_entity_domain::legal_entity::LegalEntityInput;

/// What the import stores as the company of someone it could place nowhere.
pub(super) const UNDECIDED: &str = "\u{bc95}\u{c778} \u{bbf8}\u{c815}";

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

/// Places `people` at `branch` as rows written before placements named the company.
async fn placed_before(
    owner: &PgPool,
    actor: &console_entity_application::Actor,
    branch: Uuid,
    people: &[Uuid],
) {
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
    .bind(people)
    .bind(*actor.user.as_uuid())
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

async fn store_company(owner: &PgPool, person: Uuid, company: &str) {
    sqlx::query("UPDATE employees SET company = $2 WHERE id = $1")
        .bind(person)
        .bind(company)
        .execute(owner)
        .await
        .unwrap();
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
    placed_before(&owner, &actor, branch, &[placed, chosen]).await;
    store_company(&owner, chosen, "Chosen Co").await;
    assert_eq!(
        companies(&owner, &[placed, chosen, nowhere]).await,
        [UNDECIDED, "Chosen Co", UNDECIDED]
    );

    let migration = include_str!(
        "../../../../platform/db/migrations/20261224070480000_company_follows_first_placement.sql"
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

/// A renamed legal entity gives its new name to the people working for it. Someone who left before
/// the change keeps the name of their time, a company text somebody chose stays, and a name dated
/// ahead changes nothing until its day.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn people_follow_their_renamed_legal_entity(owner: PgPool) {
    let (store, actor) = tenant(&owner, ORG_A, "A").await;
    let input = |name: &str| LegalEntityInput {
        incorporated_on: Some("2020-01-01".into()),
        ..corporation(name, "000211-0123459")
    };
    let entity = store
        .create_entity(&cmd(&actor), input("Second Corp"))
        .await
        .unwrap()
        .record
        .id;
    let reg = store
        .create_registration(&cmd(&actor), entity, certificate("000-81-00014"))
        .await
        .unwrap()
        .record
        .id;
    let branch = store
        .create_workplace(&cmd(&actor), entity, workplace_from(reg, "Branch"), port())
        .await
        .unwrap()
        .record
        .id;
    let mut people = Vec::new();
    for n in 1..=3 {
        people.push(unplaced(&owner, n, Some("2026-01-02"), None).await);
    }
    placed_before(&owner, &actor, branch, &people).await;
    for (person, company) in people
        .iter()
        .zip(["Second Corp", "Second Corp", "Chosen Co"])
    {
        store_company(&owner, *person, company).await;
    }
    sqlx::query(
        "UPDATE employees SET employment_status = 'EXITED', exit_on = '2026-03-01', exit_date = '2026-03-01' WHERE id = $1",
    )
    .bind(people[1])
    .execute(&owner)
    .await
    .unwrap();

    // The certificate opened a revision today, so a name from an earlier day would not be today's.
    let days: (String, String) =
        sqlx::query_as("SELECT entity_today()::text, (entity_today() + 30)::text")
            .fetch_one(&owner)
            .await
            .unwrap();
    for (name, from) in [("Third Corp", days.0), ("Fourth Corp", days.1)] {
        let version = sqlx::query_scalar(
            "SELECT max(version) FROM legal_entity_revisions WHERE legal_entity_id = $1",
        )
        .bind(entity)
        .fetch_one(&owner)
        .await
        .unwrap();
        let renamed = Revision {
            expected_version: Some(version),
            effective_from: Some(from),
            reason_code: Some("RENAME".into()),
            input: input(name),
        };
        store
            .revise_entity(&cmd(&actor), entity, renamed)
            .await
            .unwrap();
        assert_eq!(
            companies(&owner, &people).await,
            ["Third Corp", "Second Corp", "Chosen Co"],
            "after {name}"
        );
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! Start over and the sole operator: an operations account that bound itself to its own employee
//! record keeps its name, phone and person when start over unlinks it and destroys that record.
//! Synthetic data.

use sqlx::PgPool;
use uuid::Uuid;

use crate::harness::importer;
use crate::setup_org::{dry, roster};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_self_bound_operator_keeps_its_own_name_phone_and_person(pool: PgPool) {
    let i = importer(pool).await;
    let (run, first) = dry(&i, "two-entities.xlsx", &roster(1)).await;
    i.apply(run, &first.dry_run_digest).await.unwrap();
    let (record, ..) = i.person("Synthetic Person 1").await;
    let operator = *i.f.principal.user_id.as_uuid();
    sqlx::query("UPDATE users SET is_tenant_ops = true, phone = '+821055501234' WHERE id = $1")
        .bind(operator)
        .execute(&i.owner)
        .await
        .unwrap();
    // As the sole operator's self-binding writes it: the account takes the record's person.
    sqlx::query(
        "UPDATE users SET employee_id = $2, person_id = console_bind_employee_person(org_id, $2, id) \
          WHERE id = $1",
    )
    .bind(operator)
    .bind(record)
    .execute(&i.owner)
    .await
    .unwrap();
    let read = "SELECT u.display_name, u.phone, console_person_facts(u.org_id, u.person_id) \
                 FROM users u WHERE u.id = $1";
    let before: (String, Option<String>, Option<serde_json::Value>) = sqlx::query_as(read)
        .bind(operator)
        .fetch_one(&i.owner)
        .await
        .unwrap();
    assert!(
        before.2.is_some(),
        "the bound account reads its person's facts"
    );

    let job =
        i.f.hr
            .start_setup_reset(i.f.principal.clone())
            .await
            .unwrap();
    assert_eq!(job.state.as_str(), "done", "{:?}", job.error);
    let destroyed: bool =
        sqlx::query_scalar("SELECT pii_destroyed_at IS NOT NULL FROM employees WHERE id = $1")
            .bind(record)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    assert!(destroyed, "the record itself is destroyed");
    let (person, employee): (Uuid, Option<Uuid>) =
        sqlx::query_as("SELECT person_id, employee_id FROM users WHERE id = $1")
            .bind(operator)
            .fetch_one(&i.owner)
            .await
            .unwrap();
    assert_eq!(
        (person, employee),
        (operator, None),
        "its own person, unlinked"
    );
    let after: (String, Option<String>, Option<serde_json::Value>) = sqlx::query_as(read)
        .bind(operator)
        .fetch_one(&i.owner)
        .await
        .unwrap();
    assert_eq!((&after.0, &after.1), (&before.0, &before.1));
    let fact = |facts: &Option<serde_json::Value>, key: &str| {
        facts.as_ref().and_then(|f| f.get(key)).cloned()
    };
    let name = |facts: &Option<serde_json::Value>| {
        fact(facts, "display_name").or_else(|| fact(facts, "legal_name"))
    };
    assert_eq!(name(&after.2), name(&before.2), "its person's name");
}

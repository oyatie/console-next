// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
//! The previous writer's projection must work through deployment and rollback.
use sqlx::PgPool;
use uuid::Uuid;

const PREVIOUS: i64 = 20261217011000000;

async fn previous_writer(pool: &PgPool, org: Uuid, employee: Uuid, actor: Uuid, seq: i16) {
    sqlx::query(
        "INSERT INTO employee_emergency_contacts
        (org_id, employee_id, created_by, seq, name, relation, phone_e164)
        VALUES ($1, $2, $3, $4, 'Emergency contact', 'OTHER', '+12025550123')",
    )
    .bind(org)
    .bind(employee)
    .bind(actor)
    .bind(seq)
    .execute(pool)
    .await
    .unwrap();
}

#[sqlx::test(migrations = false)]
async fn existing_contacts_and_legacy_writes_survive_expand_and_replay(pool: PgPool) {
    let migrator = sqlx::migrate!("./migrations");
    migrator.run_to(PREVIOUS, &pool).await.unwrap();
    let (org, actor, employee) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
    sqlx::query("INSERT INTO organizations (id, slug, name) VALUES ($1, 'upgrade-sample', 'Test')")
        .bind(org)
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO users (id, org_id, display_name, roles)
        VALUES ($1, $2, 'Test administrator', ARRAY['ADMIN'])",
    )
    .bind(actor)
    .bind(org)
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO employees (id, org_id, company, name, source_filename, source_sheet, source_row, source_key)
        VALUES ($1, $2, 'Test', 'Test employee', 'sample.xlsx', 'People', 1, '1')")
        .bind(employee).bind(org).execute(&pool).await.unwrap();
    previous_writer(&pool, org, employee, actor, 1).await;

    migrator.run(&pool).await.unwrap();
    previous_writer(&pool, org, employee, actor, 2).await;
    migrator.run(&pool).await.unwrap();
    let unchanged: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM employee_emergency_contacts
        WHERE org_id=$1 AND employee_id=$2 AND source IS NULL
        AND confirmed_at IS NULL AND NOT contact_notified",
    )
    .bind(org)
    .bind(employee)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(unchanged, 2);
    for statement in [
        "UPDATE employee_emergency_contacts SET source = 'UNKNOWN' WHERE org_id = $1",
        "UPDATE employee_emergency_contacts SET confirmed_at = now() WHERE org_id = $1",
    ] {
        let err = sqlx::query(statement)
            .bind(org)
            .execute(&pool)
            .await
            .unwrap_err();
        assert_eq!(
            err.as_database_error().unwrap().code().as_deref(),
            Some("23514")
        );
    }
}

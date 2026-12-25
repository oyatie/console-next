// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
//! The value memory gains the company field, and later the exit date, without touching what it
//! held: the schema a binary one release older reads still holds every row it wrote, and that
//! binary reads a row of either as a field it does not know, which its reader skips.
use sqlx::PgPool;
use uuid::Uuid;

/// The migration before the first of them, and the fields they admit.
const BEFORE: i64 = 20261215162200000;
const GAINED: [&str; 2] = ["company", "exit_date"];

async fn remember(pool: &PgPool, org: Uuid, user: Uuid, field: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO import_value_memory (org_id, field, source_value, mapped, updated_by) \
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(org)
    .bind(field)
    .bind(format!("{field} text"))
    .bind(Uuid::new_v4().to_string())
    .bind(user)
    .execute(pool)
    .await
    .map(|_| ())
}

#[sqlx::test(migrations = false)]
async fn a_new_field_is_admitted_and_older_rows_stay(pool: PgPool) {
    let migrator = sqlx::migrate!("./migrations");
    migrator.run_to(BEFORE, &pool).await.unwrap();
    let (org, user) = (Uuid::new_v4(), Uuid::new_v4());
    sqlx::query("INSERT INTO organizations (id, slug, name) VALUES ($1, $2, 'Memory')")
        .bind(org)
        .bind(org.to_string())
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO users (id, org_id, display_name) VALUES ($1, $2, 'Importer')")
        .bind(user)
        .bind(org)
        .execute(&pool)
        .await
        .unwrap();
    let older = [
        "org_unit",
        "workplace",
        "employment_type",
        "employment_status",
        "leave_type",
    ];
    for field in older {
        remember(&pool, org, user, field).await.unwrap();
    }
    for field in GAINED {
        let refused = remember(&pool, org, user, field).await.unwrap_err();
        assert!(
            refused
                .to_string()
                .contains("import_value_memory_field_check"),
            "{refused}"
        );
    }

    migrator.run(&pool).await.unwrap();
    for field in GAINED {
        remember(&pool, org, user, field).await.unwrap();
    }
    let fields: Vec<String> = sqlx::query_scalar(
        "SELECT field FROM import_value_memory WHERE org_id = $1 ORDER BY field",
    )
    .bind(org)
    .fetch_all(&pool)
    .await
    .unwrap();
    let mut expected: Vec<&str> = older.into_iter().chain(GAINED).collect();
    expected.sort_unstable();
    assert_eq!(fields, expected);
    // A field nobody declared is still refused.
    assert!(remember(&pool, org, user, "address").await.is_err());
}

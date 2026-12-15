// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Accounts unlinked before the account trigger gave them their own person still shared their
//! former employee's person; the migration gives each its own, with the name it showed, and
//! leaves linked accounts as they are. Synthetic data.

use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrations = false)]
async fn accounts_unlinked_before_the_upgrade_get_their_own_person(pool: PgPool) {
    let migrator = sqlx::migrate!("./migrations");
    migrator.run_to(20261215162200000, &pool).await.unwrap();
    let org = Uuid::new_v4();
    sqlx::query("INSERT INTO organizations(id,slug,name) VALUES($1,$2,'Synthetic upgrade')")
        .bind(org)
        .bind(org.to_string())
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employees(org_id,company,name,employee_number,birth_date,source_filename,\
           source_sheet,source_row,source_key) \
         SELECT $1,'Co','Worker '||n,'U-'||n,'1990-01-01','legacy','legacy',n,'legacy-'||n \
           FROM generate_series(1,2) n",
    )
    .bind(org)
    .execute(&pool)
    .await
    .unwrap();
    let accounts: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "INSERT INTO users(org_id,employee_id,display_name) \
         SELECT org_id,id,name FROM employees WHERE org_id=$1 ORDER BY employee_number \
         RETURNING id, employee_id",
    )
    .bind(org)
    .fetch_all(&pool)
    .await
    .unwrap();
    let (unlinked, linked) = (accounts[0], accounts[1]);
    // Unlinked the way every unlink path wrote it before this release: the person stays.
    sqlx::query("UPDATE users SET employee_id = NULL WHERE id = $1")
        .bind(unlinked.0)
        .execute(&pool)
        .await
        .unwrap();
    let shared: Uuid = sqlx::query_scalar("SELECT person_id FROM users WHERE id = $1")
        .bind(unlinked.0)
        .fetch_one(&pool)
        .await
        .unwrap();
    let shown: String =
        sqlx::query_scalar("SELECT display_name FROM person_accounts_current WHERE id = $1")
            .bind(unlinked.0)
            .fetch_one(&pool)
            .await
            .unwrap();
    migrator.run(&pool).await.unwrap();
    let own: (Uuid, String) =
        sqlx::query_as("SELECT person_id, display_name FROM person_accounts_current WHERE id = $1")
            .bind(unlinked.0)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(own, (unlinked.0, shown));
    assert_ne!(shared, unlinked.0);
    let still: bool = sqlx::query_scalar(
        "SELECT u.person_id = b.person_id FROM users u JOIN employee_person_bindings b \
           ON b.org_id = u.org_id AND b.employee_id = u.employee_id WHERE u.id = $1",
    )
    .bind(linked.0)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(still, "a linked account keeps its employee's person");
}

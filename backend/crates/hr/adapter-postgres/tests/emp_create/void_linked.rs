// SPDX-License-Identifier: LicenseRef-Proprietary
//! After go-live a registration with a sign-in account linked to it is not voided, so the
//! retention purge can never destroy a live account's person: unlink first. Synthetic data.

use console_platform_test_support::soft_passkey::passkey_service;
use sqlx::PgPool;

use crate::fixture::fixture;
use crate::void::{SECOND, code, go_live, register, version, void_body};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_with_a_linked_account_is_not_voided_after_go_live(pool: PgPool) {
    let f = fixture(pool.clone()).await;
    let passkeys = passkey_service();
    let org = *f.principal.org_id.as_uuid();
    let id = register(&f, "linked-void", "2026-09-01", "L-001").await;
    sqlx::query(
        "INSERT INTO users (id, display_name, roles, org_id, employee_id) \
         VALUES (gen_random_uuid(), 'Synthetic Colleague', '{}', $1, $2)",
    )
    .bind(org)
    .bind(id)
    .execute(&pool)
    .await
    .unwrap();
    go_live(&pool, org).await;
    let refused = f.hr.void_employee(
        f.principal.clone(),
        &passkeys,
        id,
        void_body(version(&pool, id).await, true),
        SECOND,
    );
    assert_eq!(code(refused.await), (409, "account_linked"));
    let status: String =
        sqlx::query_scalar("SELECT employment_status FROM employees WHERE id = $1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_ne!(status, "VOIDED");
}

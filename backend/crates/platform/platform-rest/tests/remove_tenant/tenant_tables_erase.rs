// SPDX-License-Identifier: LicenseRef-Proprietary
//! Tenant erasure cleans up action inbox comments, roster field values, and setup step owners.

use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn force_erase_removes_inbox_comments_roster_field_values_and_step_owners(owner: PgPool) {
    let h = Harness::new(&owner).await;
    let admin = seed_platform_admin(&owner).await;
    let token = h.token(admin, OrgId::platform(), true).await;
    let service = h.service();
    let org = onboard(&service, &token, "erase-extra-tables").await;
    let tenant_user: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE org_id = $1 LIMIT 1")
        .bind(org)
        .fetch_one(&owner)
        .await
        .unwrap();

    sqlx::query(
        "INSERT INTO action_inbox_comments (org_id, item_id, author_id, body, redacted_at, redacted_by) \
         VALUES ($1, 'item:erase-test-1', $2, 'Initial comment', NULL, NULL), \
                ($1, 'item:erase-test-2', $2, '[redacted]', now(), $2)",
    )
    .bind(org)
    .bind(tenant_user)
    .execute(&owner)
    .await
    .unwrap();

    let employee_id: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'Test Co', 'Erase Worker', 'test.xlsx', 'Sheet1', 1, 'erase-worker-1') RETURNING id",
    )
    .bind(org)
    .fetch_one(&owner)
    .await
    .unwrap();

    let field_id: Uuid = sqlx::query_scalar(
        "INSERT INTO roster_field_definitions (org_id, label, value_type, section, choices, created_by) \
         VALUES ($1, 'Badge Number', 'TEXT', 'PERSONAL', '[]'::jsonb, $2) RETURNING id",
    )
    .bind(org)
    .bind(tenant_user)
    .fetch_one(&owner)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO roster_field_values (org_id, employee_id, field_id, value_text, updated_by) \
         VALUES ($1, $2, $3, 'B-101', $4)",
    )
    .bind(org)
    .bind(employee_id)
    .bind(field_id)
    .bind(tenant_user)
    .execute(&owner)
    .await
    .unwrap();

    sqlx::query(
        "INSERT INTO tenant_setup_step_owners (org_id, step_key, owner_user_id, assigned_by) \
         VALUES ($1, 'employees', $2, $2)",
    )
    .bind(org)
    .bind(tenant_user)
    .execute(&owner)
    .await
    .unwrap();

    archive_org(&service, &token, org).await;
    governed_erase::due(&owner, org, *admin.as_uuid()).await;

    let erased: i64 =
        sqlx::query_scalar("SELECT platform_run_tenant_erase(platform_claim_due_tenant_erase())")
            .fetch_one(&h.force_pool)
            .await
            .unwrap();
    assert_eq!(erased, 1);
    assert!(!org_exists(&owner, org).await);

    for table in [
        "action_inbox_comments",
        "roster_field_values",
        "roster_field_definitions",
        "tenant_setup_step_owners",
    ] {
        assert_eq!(
            count_in_org(&owner, table, org).await,
            0,
            "every {table} row for the erased tenant must be removed"
        );
    }
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! As-of directory reads and exports resolve employment periods from `employment_heads`
//! across rehires and transfers (period 1, gap between periods, and period 2).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;

use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::directory::read_export::ExportPurposeQuery;
use console_hr_adapter_postgres::directory::read_filters::EmployeeListQuery;
use console_hr_domain::import::normalize::status_code;
use console_kernel_core::{BranchScope, OrgId};
use console_platform_authz::{Principal, Role};
use console_platform_test_support::{runtime_role_pool, seed_org_and_super_admin};
use futures::StreamExt;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn as_of_directory_and_export_reflect_rehire_periods_gap_and_transfer(owner: PgPool) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&owner, *org.as_uuid(), "asof-rehire").await;

    let le1: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (org_id, needs_confirmation, created_change_mode) \
         VALUES ($1, true, 'MIGRATION') RETURNING id",
    )
    .bind(org.as_uuid())
    .fetch_one(&owner)
    .await
    .unwrap();
    let wp1: Uuid = sqlx::query_scalar(
        "INSERT INTO workplaces (org_id, legal_entity_id, needs_confirmation, created_change_mode) \
         VALUES ($1, $2, true, 'MIGRATION') RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(le1)
    .fetch_one(&owner)
    .await
    .unwrap();
    let wp2: Uuid = sqlx::query_scalar(
        "INSERT INTO workplaces (org_id, legal_entity_id, needs_confirmation, created_change_mode) \
         VALUES ($1, $2, true, 'MIGRATION') RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(le1)
    .fetch_one(&owner)
    .await
    .unwrap();

    let le2: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (org_id, needs_confirmation, created_change_mode) \
         VALUES ($1, true, 'MIGRATION') RETURNING id",
    )
    .bind(org.as_uuid())
    .fetch_one(&owner)
    .await
    .unwrap();
    let wp3: Uuid = sqlx::query_scalar(
        "INSERT INTO workplaces (org_id, legal_entity_id, needs_confirmation, created_change_mode) \
         VALUES ($1, $2, true, 'MIGRATION') RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(le2)
    .fetch_one(&owner)
    .await
    .unwrap();

    // Current employees row reflects the 2024 rehire (overwriting 2019 hire and 2021 exit).
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, org_unit, position, employment_status, \
         hire_date, exit_date, source_filename, source_sheet, source_row, source_key) \
         VALUES ($1, 'Co Two', 'Rehire Worker', 'Gamma', 'Principal', 'ACTIVE', \
                 '2024-03-01', NULL, 'test.xlsx', 'Sheet1', 1, 'rehire-1') RETURNING id",
    )
    .bind(org.as_uuid())
    .fetch_one(&owner)
    .await
    .unwrap();

    // Period 1: hired 2019-01-01, exited 2021-06-30.
    let period1: Uuid = sqlx::query_scalar(
        "INSERT INTO employment_heads (org_id, employee_id, legal_entity_id, \
         valid_from, valid_to, hire_date, exit_date, cause, continuity) \
         VALUES ($1, $2, $3, \
                 ('2019-01-01'::date::timestamp AT TIME ZONE 'Asia/Seoul'), \
                 (('2021-06-30'::date + 1)::timestamp AT TIME ZONE 'Asia/Seoul'), \
                 '2019-01-01', '2021-06-30', 'HIRE', 'NEW') RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(employee)
    .bind(le1)
    .fetch_one(&owner)
    .await
    .unwrap();

    // Period 2: rehired 2024-03-01, currently active.
    sqlx::query(
        "INSERT INTO employment_heads (org_id, employee_id, legal_entity_id, \
         valid_from, valid_to, hire_date, exit_date, predecessor_employment_id, cause, continuity) \
         VALUES ($1, $2, $3, \
                 ('2024-03-01'::date::timestamp AT TIME ZONE 'Asia/Seoul'), \
                 NULL, '2024-03-01', NULL, $4, 'REHIRE', 'REHIRE')",
    )
    .bind(org.as_uuid())
    .bind(employee)
    .bind(le2)
    .bind(period1)
    .execute(&owner)
    .await
    .unwrap();

    // Assignments: wp1 (2019-01-01..2020-01-01), transferred to wp2 (2020-01-01..2021-07-01),
    // then rehired at le2/wp3 (2024-03-01..NULL).
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, \
         valid_from, valid_to, cause, actor_id, command_id) VALUES \
         ($1, $2, $3, $4, '2019-01-01', '2020-01-01', 'HIRE', $8, gen_random_uuid()), \
         ($1, $2, $3, $5, '2020-01-01', '2021-07-01', 'TRANSFER', $8, gen_random_uuid()), \
         ($1, $2, $6, $7, '2024-03-01', NULL, 'HIRE', $8, gen_random_uuid())",
    )
    .bind(org.as_uuid())
    .bind(employee)
    .bind(le1)
    .bind(wp1)
    .bind(wp2)
    .bind(le2)
    .bind(wp3)
    .bind(admin.as_uuid())
    .execute(&owner)
    .await
    .unwrap();

    // Lifecycle events: transfer on 2020-01-01, rehire on 2024-03-01.
    sqlx::query(
        "INSERT INTO employee_lifecycle_events (org_id, employee_id, event_type, \
         from_status, to_status, from_org_unit, to_org_unit, from_position, to_position, \
         effective_date, comment, signoffs, created_by, state) VALUES \
         ($1, $2, 'TRANSFER', 'ACTIVE', 'ACTIVE', 'Alpha', 'Beta', 'Staff', 'Lead', \
          '2020-01-01', 'Transfer', '{}'::jsonb, $3, 'APPLIED'), \
         ($1, $2, 'REHIRE', 'EXITED', 'ACTIVE', 'Beta', 'Gamma', 'Lead', 'Principal', \
          '2024-03-01', 'Rehire', '{}'::jsonb, $3, 'APPLIED')",
    )
    .bind(org.as_uuid())
    .bind(employee)
    .bind(admin.as_uuid())
    .execute(&owner)
    .await
    .unwrap();

    let hr = HrService::new(runtime_role_pool(&owner).await);
    let principal = Principal::new(
        admin,
        org,
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    );

    let read_on = |as_of: &str| {
        let hr = hr.clone();
        let principal = principal.clone();
        let query = EmployeeListQuery {
            as_of: Some(as_of.to_owned()),
            ..EmployeeListQuery::default()
        };
        async move {
            let page = hr.list_employees(principal, query).await.unwrap();
            assert_eq!(page.items.len(), 1);
            page.items.into_iter().next().unwrap().employee
        }
    };

    // Period 1 before transfer: ACTIVE at le1/wp1, Alpha/Staff, hired 2019-01-01, no exit yet.
    let p1_before = read_on("2019-06-01").await;
    assert_eq!(p1_before.status.as_deref(), Some("ACTIVE"));
    assert_eq!(p1_before.hire_date.as_deref(), Some("2019-01-01"));
    assert_eq!(p1_before.exit_date.as_deref(), None);
    assert_eq!(p1_before.legal_entity_id, Some(le1));
    assert_eq!(p1_before.workplace_id, Some(wp1));
    assert_eq!(p1_before.org_unit.as_deref(), Some("Alpha"));
    assert_eq!(p1_before.position.as_deref(), Some("Staff"));
    assert!(!p1_before.home_branch_review_required);

    // Period 1 after transfer: ACTIVE at le1/wp2, Beta/Lead.
    let p1_after = read_on("2020-06-01").await;
    assert_eq!(p1_after.status.as_deref(), Some("ACTIVE"));
    assert_eq!(p1_after.hire_date.as_deref(), Some("2019-01-01"));
    assert_eq!(p1_after.exit_date.as_deref(), None);
    assert_eq!(p1_after.legal_entity_id, Some(le1));
    assert_eq!(p1_after.workplace_id, Some(wp2));
    assert_eq!(p1_after.org_unit.as_deref(), Some("Beta"));
    assert_eq!(p1_after.position.as_deref(), Some("Lead"));

    // Gap between period 1 and period 2: EXITED (not PRE_HIRE), retains period 1 exit & last placement.
    let gap = read_on("2022-06-01").await;
    assert_eq!(gap.status.as_deref(), Some("EXITED"));
    assert_eq!(gap.hire_date.as_deref(), Some("2019-01-01"));
    assert_eq!(gap.exit_date.as_deref(), Some("2021-06-30"));
    assert_eq!(gap.legal_entity_id, Some(le1));
    assert_eq!(gap.workplace_id, Some(wp2));
    assert!(gap.home_branch_review_required);

    // Period 2 after rehire: ACTIVE at le2/wp3, Gamma/Principal, hired 2024-03-01.
    let p2 = read_on("2024-06-01").await;
    assert_eq!(p2.status.as_deref(), Some("ACTIVE"));
    assert_eq!(p2.hire_date.as_deref(), Some("2024-03-01"));
    assert_eq!(p2.exit_date.as_deref(), None);
    assert_eq!(p2.legal_entity_id, Some(le2));
    assert_eq!(p2.workplace_id, Some(wp3));
    assert_eq!(p2.org_unit.as_deref(), Some("Gamma"));
    assert_eq!(p2.position.as_deref(), Some("Principal"));
    assert!(!p2.home_branch_review_required);

    // Export as of the gap reports EXITED with 2019-01-01 hire and 2021-06-30 exit.
    let (_, mut stream) = hr
        .export_employees_csv(
            principal,
            EmployeeListQuery {
                as_of: Some("2022-06-01".to_owned()),
                ..EmployeeListQuery::default()
            },
            ExportPurposeQuery {
                export_purpose: Some("AUDIT_RESPONSE".to_owned()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let mut csv_text = String::new();
    while let Some(chunk) = stream.next().await {
        csv_text.push_str(&chunk.unwrap());
    }
    assert!(csv_text.contains("2019-01-01"), "{csv_text}");
    assert!(csv_text.contains("2021-06-30"), "{csv_text}");
    // The file says the status in the words the import reads back.
    let mut words = csv_text.lines().nth(1).unwrap().split(',');
    assert!(
        words.any(|word| status_code(word) == Some("EXITED")),
        "{csv_text}"
    );
}

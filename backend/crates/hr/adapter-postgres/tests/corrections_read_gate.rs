// SPDX-License-Identifier: LicenseRef-Proprietary
//! `GET /employees/{id}/corrections` enforces each field's dedicated-read gate across
//! read-only directory readers, person-scoped managers, and org-wide managers.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::{BTreeMap, BTreeSet};

use console_hr_adapter_postgres::HrService;
use console_hr_adapter_postgres::corrections::read::EmployeeCorrectionsQuery;
use console_kernel_core::{BranchScope, OrgId};
use console_platform_authz::access::{NodeKind, ScopeGrant};
use console_platform_authz::{Feature, Principal};
use console_platform_test_support::{runtime_role_pool, seed_org_and_super_admin};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn corrections_read_respects_directory_personal_and_register_gates(owner: PgPool) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&owner, *org.as_uuid(), "corr-gate").await;
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO legal_entities (org_id, needs_confirmation, created_change_mode) \
         VALUES ($1, false, 'MIGRATION') RETURNING id",
    )
    .bind(org.as_uuid())
    .fetch_one(&owner)
    .await
    .unwrap();
    let workplace: Uuid = sqlx::query_scalar(
        "INSERT INTO workplaces (org_id, legal_entity_id, needs_confirmation, created_change_mode) \
         VALUES ($1, $2, false, 'MIGRATION') RETURNING id",
    )
    .bind(org.as_uuid())
    .bind(entity)
    .fetch_one(&owner)
    .await
    .unwrap();
    let employee: Uuid = sqlx::query_scalar(
        "INSERT INTO employees (org_id, company, name, source_filename, source_sheet, source_row, source_key, hire_date) \
         VALUES ($1, 'Co', 'Kim', 'test.xlsx', 'Sheet1', 1, 'corr-emp-1', '2025-01-02') RETURNING id",
    )
    .bind(org.as_uuid())
    .fetch_one(&owner)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO employment_assignments (org_id, employee_id, legal_entity_id, workplace_id, valid_from, cause, actor_id, command_id) \
         VALUES ($1, $2, $3, $4, '2025-01-02', 'HIRE', $5, gen_random_uuid())",
    )
    .bind(org.as_uuid())
    .bind(employee)
    .bind(entity)
    .bind(workplace)
    .bind(admin.as_uuid())
    .execute(&owner)
    .await
    .unwrap();

    let rows = [
        ("name", json!("Old Name"), json!("New Name")),
        ("name_hanja", json!("金"), json!("李")),
        ("name_en", json!("Kim"), json!("Lee")),
        ("nationality", json!("KR"), json!("US")),
        ("photo", json!("old-photo"), json!("new-photo")),
        ("sex", json!("MALE"), json!("FEMALE")),
        ("careers", json!([]), json!([{"employer_name": "Acme"}])),
        ("exit_reason", json!("VOLUNTARY"), json!("CONTRACT_END")),
        ("register_note", json!("old note"), json!("new note")),
        (
            "address",
            json!({"road": "Old Rd"}),
            json!({"road": "New Rd"}),
        ),
    ];
    for (field, old_val, new_val) in rows {
        sqlx::query(
            "INSERT INTO employee_corrections (org_id, employee_id, field, old_value, new_value, reason_code, note, corrected_by) \
             VALUES ($1, $2, $3, $4, $5, 'CORRECTION', 'sensitive note', $6)",
        )
        .bind(org.as_uuid())
        .bind(employee)
        .bind(field)
        .bind(old_val)
        .bind(new_val)
        .bind(admin.as_uuid())
        .execute(&owner)
        .await
        .unwrap();
    }

    let hr = HrService::new(runtime_role_pool(&owner).await);
    let make_principal = |grants: Vec<ScopeGrant>| {
        Principal::new(admin, org, BTreeSet::new(), BranchScope::All).with_scope_grants(grants)
    };

    let reader = make_principal(vec![ScopeGrant {
        feature: Feature::EmployeeDirectoryRead,
        kind: NodeKind::Tenant,
        id: *org.as_uuid(),
    }]);
    let scoped_manager = make_principal(vec![
        ScopeGrant {
            feature: Feature::EmployeeDirectoryRead,
            kind: NodeKind::LegalEntity,
            id: entity,
        },
        ScopeGrant {
            feature: Feature::EmployeeDirectoryManage,
            kind: NodeKind::LegalEntity,
            id: entity,
        },
    ]);
    let org_manager = make_principal(vec![
        ScopeGrant {
            feature: Feature::EmployeeDirectoryRead,
            kind: NodeKind::Tenant,
            id: *org.as_uuid(),
        },
        ScopeGrant {
            feature: Feature::EmployeeDirectoryManage,
            kind: NodeKind::Tenant,
            id: *org.as_uuid(),
        },
    ]);

    let by_field =
        |items: Vec<console_hr_adapter_postgres::corrections::read::EmployeeCorrectionItem>| {
            items
                .into_iter()
                .map(|item| (item.field.clone(), item))
                .collect::<BTreeMap<_, _>>()
        };

    let reader_map = by_field(
        hr.employee_corrections(reader, employee, EmployeeCorrectionsQuery::default())
            .await
            .unwrap()
            .items,
    );
    assert_eq!(reader_map["name"].after, json!("New Name"));
    for field in [
        "name_hanja",
        "name_en",
        "nationality",
        "photo",
        "sex",
        "careers",
        "exit_reason",
        "register_note",
        "address",
    ] {
        assert_eq!(
            reader_map[field].before,
            Some(Value::Null),
            "reader {field} before"
        );
        assert_eq!(reader_map[field].after, Value::Null, "reader {field} after");
        assert_eq!(reader_map[field].note, None, "reader {field} note");
    }

    let scoped_map = by_field(
        hr.employee_corrections(
            scoped_manager,
            employee,
            EmployeeCorrectionsQuery::default(),
        )
        .await
        .unwrap()
        .items,
    );
    assert_eq!(scoped_map["name_hanja"].after, json!("李"));
    assert_eq!(scoped_map["name_en"].after, json!("Lee"));
    assert_eq!(scoped_map["nationality"].after, json!("US"));
    assert_eq!(scoped_map["photo"].after, json!("new-photo"));
    for field in ["sex", "careers", "exit_reason", "register_note", "address"] {
        assert_eq!(
            scoped_map[field].before,
            Some(Value::Null),
            "scoped {field} before"
        );
        assert_eq!(scoped_map[field].after, Value::Null, "scoped {field} after");
        assert_eq!(scoped_map[field].note, None, "scoped {field} note");
    }

    let org_map = by_field(
        hr.employee_corrections(org_manager, employee, EmployeeCorrectionsQuery::default())
            .await
            .unwrap()
            .items,
    );
    assert_eq!(org_map["sex"].after, json!("FEMALE"));
    assert_eq!(org_map["exit_reason"].after, json!("CONTRACT_END"));
    assert_eq!(org_map["register_note"].after, json!("new note"));
    assert_eq!(org_map["address"].before, Some(json!("••••")));
    assert_eq!(org_map["address"].after, json!("••••"));
}

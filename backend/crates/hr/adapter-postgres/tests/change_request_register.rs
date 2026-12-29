// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A correction request shows no more of the worker register than the register itself does.
mod support;

use console_platform_authz::{
    Feature, Principal, Role,
    access::{NodeKind, ScopeGrant},
};
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use support::{SECOND, World, create, decide, principal, user, world};

/// Somebody who manages the staff records of one department, `in_a`'s, and of nobody else.
async fn department_manager(pool: &PgPool, w: &World) -> Principal {
    let (unit, org, actor) = (Uuid::new_v4(), w.org, w.hr_two);
    sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
        "INSERT INTO org_units (org_id, id) VALUES ('{org}', '{unit}'); \
         INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
         VALUES ('{org}', '{unit}', 1, gen_random_uuid(), '{actor}', decode(repeat('00', 32), 'hex'), \
           jsonb_build_object('name', 'One', 'kind', 'department', 'parent_id', NULL), '{{}}'); \
         SET session_replication_role = replica; \
         UPDATE employees SET org_unit_id = '{unit}', employment_status = 'EXITED' WHERE id = '{}'; \
         RESET session_replication_role;",
        w.in_a
    )))
    .execute(pool)
    .await
    .unwrap();
    let held = [
        Feature::EmployeeDirectoryManage,
        Feature::EmployeeDirectoryRead,
    ];
    let mut manager = principal(w.org, user(pool, w.org, None).await);
    manager.roles = [Role::Member].into();
    manager.with_scope_grants(
        held.map(|feature| ScopeGrant {
            feature,
            kind: NodeKind::Department,
            id: unit,
        })
        .to_vec(),
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn what_the_register_keeps_for_the_whole_company_stays_there(pool: PgPool) {
    let w = world(&pool).await;
    let manager = department_manager(&pool, &w).await;
    let file = |reason: &str, note: &str| {
        let changes = json!({"changes": {"exit_reason": reason, "register_note": note, "phone": "010-1234-0002"}});
        w.hr.create_change_request(
            w.hr(w.hr_one),
            create("PROFILE_CORRECTION", "EMPLOYEE", w.in_a, changes),
        )
    };
    let first = file("DISCIPLINARY_DISMISSAL", "old note").await.unwrap();
    w.hr.decide_change_request(w.hr(w.hr_two), first.id, decide("APPLY"), SECOND)
        .await
        .unwrap();
    let request = file("CONTRACT_END", "new note").await.unwrap().id;
    let register = w.hr.register_facts(manager.clone(), w.in_a).await;
    assert_eq!(register.unwrap_err().code, "scope_tenant_wide_only");

    for (reader, whole_company) in [(manager, false), (w.hr(w.hr_two), true)] {
        let seen = w.hr.change_request_values(reader, request).await.unwrap();
        for change in seen.changes {
            let old = match change.field.as_str() {
                "exit_reason" => {
                    (change.after == "CONTRACT_END").then_some("DISCIPLINARY_DISMISSAL")
                }
                "register_note" => (change.after == "new note").then_some("old note"),
                // The card opens a phone number to the department's own manager as well.
                _ => {
                    assert_eq!(change.before, Some(json!("+821012340002")));
                    continue;
                }
            };
            let old = old.expect("the new value is there for everybody who decides");
            assert_eq!(
                change.before,
                whole_company.then(|| json!(old)),
                "{}",
                change.field
            );
        }
    }
}

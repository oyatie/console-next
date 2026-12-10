// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Direct department reactivation routes through `org_usage::admit_direct`:
//! active org-change routing refuses direct reactivation with `org_change_routed`,
//! while an unrouted operating tenant restores the dissolved department.

mod common;

use common::*;
use sqlx::PgPool;
use uuid::Uuid;

const ORG: Uuid = Uuid::from_u128(0xA000_0000_0000_0000_0000_0000_0C0E_0001);
const ORG2: Uuid = Uuid::from_u128(0xA000_0000_0000_0000_0000_0000_0C0E_0002);

async fn dissolve_used_department(
    owner: &PgPool,
    org: Uuid,
    tag: &str,
) -> (
    console_entity_adapter_postgres::PgEntityStore,
    console_entity_application::Actor,
    Uuid,
) {
    let (store, actor) = tenant(owner, org, tag).await;
    let (entity, [(hq, _), _]) = two_workplaces(&store, &actor).await;
    let dept = store
        .apply_org_setup_batch(&cmd(&actor), vec![under_workplace("a", "Ops", hq)], port())
        .await
        .unwrap()
        .units[0]
        .org_unit_id;
    let kim = person(owner, &store, &actor, (entity, hq, dept), "kim").await;
    set_operating(owner, org).await;
    sqlx::query("UPDATE employees SET employment_status = 'EXITED' WHERE id = $1")
        .bind(kim)
        .execute(owner)
        .await
        .unwrap();
    let dissolved = store
        .dissolve_org_unit(&cmd(&actor), dept, 1, port())
        .await
        .unwrap();
    assert_eq!(dissolved.change_mode, "GOVERNED");
    assert_eq!(unit_head(owner, dept).await.1, "dissolved");
    (store, actor, dept)
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn routed_operating_tenant_refuses_direct_reactivate(owner: PgPool) {
    let (store, actor, dept) = dissolve_used_department(&owner, ORG, "R").await;
    sqlx::query(
        "INSERT INTO tenant_setting_overrides (org_id, key, value, set_by, reason_code) \
         VALUES ($1, 'approval.policy.org_structure', '\"route\"', $2, 'BW01')",
    )
    .bind(ORG)
    .bind(*actor.user.as_uuid())
    .execute(&owner)
    .await
    .unwrap();

    let (refusal, _, remedy) = code(
        store
            .reactivate_org_unit(&cmd(&actor), dept, 2, port())
            .await
            .unwrap_err(),
    );
    assert_eq!(
        (refusal, remedy),
        ("org_change_routed", Some("submit_org_change"))
    );
    let (_, status, _, version) = unit_head(&owner, dept).await;
    assert_eq!((status.as_str(), version), ("dissolved", 2));
    let audits: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM audit_events WHERE action = 'org_unit.reactivate'",
    )
    .fetch_one(&owner)
    .await
    .unwrap();
    assert_eq!(audits, 0);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn unrouted_operating_tenant_reactivates_dissolved_department(owner: PgPool) {
    let (store, actor, dept) = dissolve_used_department(&owner, ORG2, "U").await;
    let restored = store
        .reactivate_org_unit(&cmd(&actor), dept, 2, port())
        .await
        .unwrap();
    assert_eq!(restored.change_mode, "GOVERNED");
    let (_, status, _, version) = unit_head(&owner, dept).await;
    assert_eq!((status.as_str(), version), ("active", 3));
}

// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
pub(super) async fn seed_branch(pool: &PgPool, region_name: &str, branch_name: &str) -> BranchId {
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) SELECT $1,'work_orders',true,'work-order-fixture' WHERE NOT EXISTS(SELECT 1 FROM tenant_module_enrollments WHERE org_id=$1 AND module_key='work_orders')").bind(*OrgId::one().as_uuid()).execute(pool).await.unwrap();
    sqlx::query(
        "INSERT INTO organizations (id, slug, name) VALUES ($1, 'sae', 'SAE') \
         ON CONFLICT (id) DO NOTHING",
    )
    .bind(*OrgId::one().as_uuid())
    .execute(pool)
    .await
    .unwrap();
    let region_id: uuid::Uuid =
        sqlx::query_scalar("INSERT INTO regions (name, org_id) VALUES ($1, $2) RETURNING id")
            .bind(region_name)
            .bind(*OrgId::one().as_uuid())
            .fetch_one(pool)
            .await
            .unwrap();
    let branch_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO branches (region_id, name, org_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(region_id)
    .bind(branch_name)
    .bind(*OrgId::one().as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    BranchId::from_uuid(branch_id)
}

pub(super) async fn seed_other_org_branch(pool: &PgPool, org: OrgId) -> BranchId {
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) SELECT $1,'work_orders',true,'work-order-fixture' WHERE NOT EXISTS(SELECT 1 FROM tenant_module_enrollments WHERE org_id=$1 AND module_key='work_orders')").bind(*org.as_uuid()).execute(pool).await.unwrap();
    let region_id: uuid::Uuid =
        sqlx::query_scalar("INSERT INTO regions (name, org_id) VALUES ($1, $2) RETURNING id")
            .bind("Other Region")
            .bind(*org.as_uuid())
            .fetch_one(pool)
            .await
            .unwrap();
    let branch_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO branches (region_id, name, org_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(region_id)
    .bind("Test Bay C")
    .bind(*org.as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    BranchId::from_uuid(branch_id)
}

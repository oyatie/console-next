// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn seed_branch(pool: &PgPool, region_name: &str, branch_name: &str) -> BranchId {
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) SELECT $1,'equipment',true,'equipment test' WHERE NOT EXISTS (SELECT 1 FROM tenant_module_enrollments WHERE org_id=$1 AND module_key='equipment')")
        .bind(OrgId::one().as_uuid()).execute(pool).await.unwrap();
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

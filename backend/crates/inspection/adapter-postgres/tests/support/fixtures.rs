// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn seed_branch(pool: &PgPool, region_name: &str, branch_name: &str) -> BranchId {
    let region_id: uuid::Uuid =
        sqlx::query_scalar("INSERT INTO regions (name, org_id) VALUES ($1, $2) RETURNING id")
            .bind(format!("{region_name}-{}", uuid::Uuid::new_v4()))
            .bind(*OrgId::one().as_uuid())
            .fetch_one(pool)
            .await
            .unwrap();
    let branch_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO branches (region_id, name, org_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(region_id)
    .bind(format!("{branch_name}-{}", uuid::Uuid::new_v4()))
    .bind(*OrgId::one().as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    BranchId::from_uuid(branch_id)
}

pub(super) async fn seed_user(
    pool: &PgPool,
    name: &str,
    role: &str,
    team: Option<&str>,
    branch: BranchId,
) -> UserId {
    let id = UserId::new();
    sqlx::query(
        "INSERT INTO users (id, display_name, roles, team, org_id) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(*id.as_uuid())
    .bind(format!("{name}-{}", uuid::Uuid::new_v4()))
    .bind(Vec::from([role]))
    .bind(team)
    .bind(*OrgId::one().as_uuid())
    .execute(pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO user_branches (user_id, branch_id, org_id) VALUES ($1, $2, $3)")
        .bind(*id.as_uuid())
        .bind(*branch.as_uuid())
        .bind(*OrgId::one().as_uuid())
        .execute(pool)
        .await
        .unwrap();
    id
}

pub(super) async fn seed_equipment(
    pool: &PgPool,
    branch: BranchId,
    management_no: &str,
    site_name: &str,
    equipment_no: &str,
) -> EquipmentId {
    let customer_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO registry_customers (branch_id, name, org_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(*branch.as_uuid())
    .bind(format!("고객-{site_name}-{}", uuid::Uuid::new_v4()))
    .bind(*OrgId::one().as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    let site_id: uuid::Uuid = sqlx::query_scalar(
        "INSERT INTO registry_sites (branch_id, customer_id, name, org_id) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(*branch.as_uuid())
    .bind(customer_id)
    .bind(site_name)
    .bind(*OrgId::one().as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    let id = sqlx::query_scalar(
        r#"
        INSERT INTO registry_equipment (
            branch_id, customer_id, site_id, equipment_no, management_no, model, vin,
            vehicle_registration_no, manufacturer_code, kind_code, power_code, status,
            specification, ton_text, source_sheet, source_row, updated_at, org_id
        )
        VALUES ($1, $2, $3, $4, $5, 'GTS30D', $6, $7,
                'GLD', 'FBR', 'BATTERY', '임대', '입식', '3톤', 'inspection', 1, now(), $8)
        RETURNING id
        "#,
    )
    .bind(*branch.as_uuid())
    .bind(customer_id)
    .bind(site_id)
    .bind(equipment_no)
    .bind(management_no)
    .bind(format!("VIN-{management_no}"))
    .bind(format!("검사차량-{management_no}"))
    .bind(*OrgId::one().as_uuid())
    .fetch_one(pool)
    .await
    .unwrap();
    EquipmentId::from_uuid(id)
}

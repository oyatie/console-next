// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn seed_branch(pool: &PgPool, org: Uuid, region: Uuid, name: &str) -> Uuid {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO branches (id, region_id, name, org_id) VALUES ($1, $2, $3, $4)")
        .bind(id)
        .bind(region)
        .bind(name)
        .bind(org)
        .execute(pool)
        .await
        .unwrap();
    id
}

pub(super) async fn seed_employee(
    pool: &PgPool,
    org: Uuid,
    emp_no: &str,
    status: &str,
    id_type: Option<&str>,
    home_branch: Option<Uuid>,
    birth: Option<&str>,
    hire: &str,
) -> Uuid {
    let id = Uuid::new_v4();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO employees (id, org_id, company, name, employee_number, employment_status, \
         id_type, home_branch_id, birth_date, hire_date, hire_on, source_filename, source_sheet, \
         source_row, source_key, raw_row, source_metadata) \
         VALUES ($1,$2,'TestCo','SensitiveName',$3,$4,$5,$6,$7::date,$8,$8::date,'seed.xlsx','S1',1,$9,'{}','{}')",
    )
    .bind(id)
    .bind(org)
    .bind(emp_no)
    .bind(status)
    .bind(id_type)
    .bind(home_branch)
    .bind(birth)
    .bind(hire)
    .bind(format!("k-{id}"))
    .execute(tx.as_mut())
    .await
    .unwrap();
    tx.commit().await.unwrap();
    id
}

// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use console_kernel_core::UserId;
use sqlx::PgPool;
use uuid::Uuid;

pub const FINDINGS: &str = "/api/v1/integrity/findings";

pub async fn enroll_integrity(pool: &PgPool, org: Uuid) {
    sqlx::query(
        "INSERT INTO tenant_module_enrollments (org_id, module_key, enabled, change_ref) \
         VALUES ($1, 'integrity', true, 'integrity-test') ON CONFLICT DO NOTHING",
    )
    .bind(org)
    .execute(pool)
    .await
    .unwrap();
}

pub async fn grant_integrity(
    pool: &PgPool,
    org: Uuid,
    grantor: UserId,
    account: UserId,
    levels: &[&str],
    workplace: Option<Uuid>,
) {
    let role = Uuid::new_v4();
    let name = format!("Integrity {role}");
    sqlx::query(
        "INSERT INTO access_roles (org_id,id,name_ko,status,version,created_by) \
         VALUES ($1,$2,$4,'ACTIVE',1,$3)",
    )
    .bind(org)
    .bind(role)
    .bind(grantor.as_uuid())
    .bind(&name)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO access_role_versions (org_id,role_id,version,name_ko,status,change_mode,created_by) \
         VALUES ($1,$2,1,$4,'ACTIVE','SETUP',$3)",
    )
    .bind(org)
    .bind(role)
    .bind(grantor.as_uuid())
    .bind(&name)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) \
         VALUES ($1,$2,1,'integrity',$3)",
    )
    .bind(org)
    .bind(role)
    .bind(levels)
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,workplace_id,valid_from,effective_in_setup,change_mode,reason_code,granted_by) \
         VALUES ($1,$2,$3,$4,$5,now()-interval '1 day',true,'SETUP','TEST',$6)",
    )
    .bind(org)
    .bind(account.as_uuid())
    .bind(role)
    .bind(if workplace.is_some() { "WORKPLACE" } else { "TENANT" })
    .bind(workplace)
    .bind(grantor.as_uuid())
    .execute(pool)
    .await
    .unwrap();
}

// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;

pub(super) async fn enroll(pool: &PgPool) {
    sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,'notices',true,$2)").bind(OrgId::one().as_uuid()).bind(uuid::Uuid::new_v4().to_string()).execute(pool).await.unwrap();
}

pub(super) async fn seed_branch(pool: &PgPool, name: &str) -> BranchId {
    let org_uuid = *OrgId::one().as_uuid();
    let region: uuid::Uuid =
        sqlx::query_scalar("INSERT INTO regions (name, org_id) VALUES ($1, $2) RETURNING id")
            .bind(format!("region-{name}"))
            .bind(org_uuid)
            .fetch_one(pool)
            .await
            .unwrap();
    BranchId::from_uuid(
        sqlx::query_scalar(
            "INSERT INTO branches (region_id, name, org_id) VALUES ($1, $2, $3) RETURNING id",
        )
        .bind(region)
        .bind(name)
        .bind(org_uuid)
        .fetch_one(pool)
        .await
        .unwrap(),
    )
}

pub(super) async fn join_branch(pool: &PgPool, user: UserId, branch: BranchId) {
    sqlx::query("INSERT INTO user_branches (user_id, branch_id, org_id) VALUES ($1, $2, $3)")
        .bind(user.as_uuid())
        .bind(branch.as_uuid())
        .bind(*OrgId::one().as_uuid())
        .execute(pool)
        .await
        .unwrap();
}

pub(super) async fn seed_user(pool: &PgPool, user_id: UserId, name: &str, role: &str) {
    let name = name.to_owned();
    let role = role.to_owned();
    let event = AuditEvent::new(
        None,
        AuditAction::new("test.seed_user").unwrap(),
        "user",
        user_id.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(OrgId::one());
    with_audit(pool, event, |tx| {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO users (id, display_name, roles, org_id, is_active) VALUES ($1, $2, $3, $4, true)",
            )
            .bind(user_id.as_uuid())
            .bind(format!("{name} {}", uuid::Uuid::new_v4()))
            .bind(Vec::from([role]))
            .bind(OrgId::one().as_uuid())
            .execute(tx.as_mut())
            .await
            .map_err(DbError::Sqlx)?;
            Ok::<(), DbError>(())
        })
    })
    .await
    .unwrap();
}

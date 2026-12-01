// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
pub(super) async fn seed_staff_user(pool: &PgPool, org: OrgId, display_name: &str) -> UserId {
    let user = UserId::new();
    let display_name = display_name.to_owned();
    let event = AuditEvent::new(
        None,
        AuditAction::new("test.seed_user").unwrap(),
        "user",
        user.to_string(),
        TraceContext::generate(),
        OffsetDateTime::now_utc(),
    )
    .with_org(org);
    with_audit(pool, event, |tx| {
        Box::pin(async move {
            sqlx::query(
                "INSERT INTO users (id, display_name, roles, org_id, is_active) VALUES ($1, $2, $3, $4, true)",
            )
            .bind(*user.as_uuid())
            .bind(display_name)
            .bind(Vec::from(["SUPER_ADMIN".to_owned()]))
            .bind(*org.as_uuid())
            .execute(tx.as_mut())
            .await
            .map_err(DbError::Sqlx)?;
            Ok::<(), DbError>(())
        })
    })
    .await
    .unwrap();
    user
}

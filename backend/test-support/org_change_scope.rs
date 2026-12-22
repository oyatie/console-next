// SPDX-License-Identifier: LicenseRef-Proprietary
use console_kernel_core::UserId;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// An active department placed at a workplace in its own legal entity.
pub async fn department(pool: &PgPool, org: Uuid, admin: UserId) -> (Uuid, Uuid) {
    let (entity, workplace) = (Uuid::new_v4(), Uuid::new_v4());
    sqlx::query("INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ($1,$2,true,'MIGRATION')")
        .bind(org).bind(entity).execute(pool).await.unwrap();
    sqlx::query("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES ($1,$2,$3,true,'MIGRATION')")
        .bind(org).bind(workplace).bind(entity).execute(pool).await.unwrap();
    let unit: Uuid = sqlx::query_scalar("INSERT INTO org_units (org_id) VALUES ($1) RETURNING id")
        .bind(org)
        .fetch_one(pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) VALUES ($1,$2,1,$3,$4,$5,$6,'{}')")
        .bind(org).bind(unit).bind(Uuid::new_v4()).bind(*admin.as_uuid())
        .bind(vec![0_u8; 32]).bind(json!({ "name": "Eng", "kind": "department", "status": "active" }))
        .execute(pool).await.unwrap();
    sqlx::query("INSERT INTO org_unit_placements (org_id,org_unit_id,legal_entity_id,workplace_id,valid_from,change_mode,command_id) VALUES ($1,$2,$3,$4,'2026-01-01','MIGRATION',$5)")
        .bind(org).bind(unit).bind(entity).bind(workplace).bind(Uuid::new_v4())
        .execute(pool).await.unwrap();
    (unit, workplace)
}

/// Replace the fixture's tenant role grant with the same role at one department or workplace.
pub async fn narrow(pool: &PgPool, admin: UserId, actor: UserId, unit: Uuid, workplace: bool) {
    sqlx::query(
        "WITH previous AS (
           UPDATE access_grants SET status='REVOKED',revoked_at=now(),revoked_by=$2
           WHERE account_id=$1 AND status='ACTIVE' RETURNING org_id,account_id,role_id
         )
         INSERT INTO access_grants(org_id,account_id,role_id,scope_kind,org_unit_id,workplace_id,
           valid_from,effective_in_setup,change_mode,reason_code,granted_by)
         SELECT p.org_id,p.account_id,p.role_id,CASE WHEN $4 THEN 'WORKPLACE' ELSE 'DEPARTMENT' END,
           CASE WHEN NOT $4 THEN u.org_unit_id END,CASE WHEN $4 THEN u.workplace_id END,
           now()-interval '1 day',true,'SETUP','TEST',$2
         FROM previous p JOIN org_unit_placements u ON u.org_id=p.org_id AND u.org_unit_id=$3",
    )
    .bind(actor.as_uuid())
    .bind(admin.as_uuid())
    .bind(unit)
    .bind(workplace)
    .execute(pool)
    .await
    .unwrap();
}

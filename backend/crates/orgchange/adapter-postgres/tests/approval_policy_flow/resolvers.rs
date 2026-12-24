// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who a policy step resolves to: a unit's head, its acting head, or the holders of a grant.
use super::*;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn configured_head_and_grant_holder_resolvers_have_no_executive_fallback(pool: PgPool) {
    let org = OrgId::new();
    let admin = seed_org_and_super_admin(&pool, *org.as_uuid(), "resolvers").await;
    let drafter = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "drafter").await;
    let primary_user = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "primary").await;
    let acting_user = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "acting").await;
    let (primary_emp, _) = person_fixtures::bind_user_to_distinct_person(&pool, primary_user).await;
    let (acting_emp, _) = person_fixtures::bind_user_to_distinct_person(&pool, acting_user).await;
    person_fixtures::bind_user_to_distinct_person(&pool, drafter).await;
    org_change_fixtures::grant_org_levels(&pool, drafter, &["view", "edit"]).await;
    // An acting head who can approve is routed the step; one who cannot is skipped.
    org_change_fixtures::grant_org_approve(&pool, acting_user).await;
    enable_org_routing(&pool, org, admin).await;

    let entity = Uuid::new_v4();
    let workplace = Uuid::new_v4();
    sqlx::query("INSERT INTO legal_entities (org_id,id,needs_confirmation,created_change_mode) VALUES ($1,$2,true,'MIGRATION')")
        .bind(*org.as_uuid()).bind(entity).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,created_change_mode) VALUES ($1,$2,$3,true,'MIGRATION')")
        .bind(*org.as_uuid()).bind(workplace).bind(entity).execute(&pool).await.unwrap();
    let unit_id: Uuid =
        sqlx::query_scalar("INSERT INTO org_units (org_id) VALUES ($1) RETURNING id")
            .bind(*org.as_uuid())
            .fetch_one(&pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) VALUES ($1,$2,1,$3,$4,$5,$6,'{}')")
        .bind(*org.as_uuid()).bind(unit_id).bind(Uuid::new_v4()).bind(*admin.as_uuid())
        .bind(vec![0_u8; 32]).bind(json!({ "name": "Eng", "kind": "department", "status": "active" }))
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO org_unit_placements (org_id,org_unit_id,legal_entity_id,workplace_id,valid_from,change_mode,command_id) VALUES ($1,$2,$3,$4,'2026-01-01','MIGRATION',$5)")
        .bind(*org.as_uuid()).bind(unit_id).bind(entity).bind(workplace).bind(Uuid::new_v4())
        .execute(&pool).await.unwrap();

    let primary_appt: Uuid = sqlx::query_scalar(
        "INSERT INTO org_unit_head_appointments \
         (org_id, target_kind, target_id, employee_id, head_role, valid_from, created_by) \
         VALUES ($1, 'ORG_UNIT', $2, $3, 'PRIMARY', CURRENT_DATE, $4) RETURNING id",
    )
    .bind(*org.as_uuid())
    .bind(unit_id)
    .bind(primary_emp)
    .bind(*admin.as_uuid())
    .fetch_one(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO org_unit_head_appointments \
         (org_id, target_kind, target_id, employee_id, head_role, acting_for_appointment_id, valid_from, valid_to, created_by) \
         VALUES ($1, 'ORG_UNIT', $2, $3, 'ACTING', $4, CURRENT_DATE, CURRENT_DATE + 7, $5)",
    )
    .bind(*org.as_uuid())
    .bind(unit_id)
    .bind(acting_emp)
    .bind(primary_appt)
    .bind(*admin.as_uuid())
    .execute(&pool)
    .await
    .unwrap();

    // Someone holds the grant the second step names, or nobody could decide it.
    let payroll = seed_active_user(&pool, *org.as_uuid(), "MEMBER", "payroll").await;
    person_fixtures::bind_user_to_distinct_person(&pool, payroll).await;
    org_change_fixtures::grant_org_approve(&pool, payroll).await;
    org_change_fixtures::grant_levels(&pool, payroll, "pay", &["view", "approve"]).await;
    // Policy with ORG_UNIT_HEAD (acting allowed) + GRANT_HOLDER (finance).
    seed_policy(
        &pool,
        org,
        admin,
        1,
        &[
            ("ORG_UNIT_HEAD", None, None, true, "ANY"),
            ("GRANT_HOLDER", Some("pay::approve"), None, true, "ANY"),
        ],
    )
    .await;
    let store = released(&pool).await;
    let req_id = insert_draft(&pool, org, drafter, "ORG_UNIT", &unit_id.to_string()).await;
    let submitted = scope_org(org, store.submit(drafter, req_id)).await.unwrap();
    assert_eq!(submitted.approval_steps.len(), 2);
    assert_eq!(submitted.approval_steps[0].role_key, "org_unit_head");
    assert_eq!(
        submitted.approval_steps[0].assigned_user_id,
        Some(*acting_user.as_uuid())
    );
    assert_eq!(submitted.approval_steps[1].role_key, "pay::approve");

    // GRANT_HOLDER with NULL role_key must fail closed (no silent 'executive' fallback).
    seed_policy(
        &pool,
        org,
        admin,
        2,
        &[("GRANT_HOLDER", None, None, true, "ANY")],
    )
    .await;
    let req2 = insert_draft(&pool, org, drafter, "ORG_UNIT", &unit_id.to_string()).await;
    let err = scope_org(org, store.submit(drafter, req2))
        .await
        .unwrap_err();
    assert!(
        matches!(err, PgOrgChangeError::Domain(ref e) if e.code == Some("approval_head_unresolved")),
        "expected approval_head_unresolved, got {err:?}"
    );
}

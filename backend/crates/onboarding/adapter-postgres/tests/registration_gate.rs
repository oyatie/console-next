// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! Structure gaps are read once for the preview and the audited command, and never hold go-live:
//! each is asked for where it is used (owner).
mod common;
use common::*;
use sqlx::PgPool;
use uuid::Uuid;

/// A tenant with its terms accepted and nothing else, no legal entity, workplace or department,
/// starts operations; the preview lists what is missing, each with its fix.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn go_live_needs_no_legal_entity_workplace_or_department(owner: PgPool) {
    let (store, a) = tenant(&owner).await;
    let hash = publish(&owner, "bare-test", "Test terms", 1).await;
    store
        .accept_terms(&a, "bare-test".into(), hash)
        .await
        .unwrap();
    let p = store.preview(&a).await.unwrap();
    assert!(p.blockers.is_empty(), "{:?}", p.blockers);
    let warned: Vec<_> = p.warnings.iter().map(|w| (w.code, w.remedy)).collect();
    for line in [
        ("no_legal_entity", Some("create_legal_entity")),
        ("no_department", Some("add_department")),
    ] {
        assert!(warned.contains(&line), "{warned:?}");
    }
    let rail = store.checklist(&a).await.unwrap();
    for key in ["entity", "workplace", "org"] {
        let step = rail.steps.iter().find(|s| s.key == key).unwrap();
        assert_eq!(
            step.state,
            console_onboarding_domain::StepState::Attention,
            "{key}"
        );
    }
    store.go_live(&a, p.digest, false, true).await.unwrap();
    assert_eq!(snapshot(&owner, &a).await.0, "OPERATING");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_missing_registration_is_listed_until_pending_or_numbered_and_never_holds_go_live(
    owner: PgPool,
) {
    let (store, a) = tenant(&owner).await;
    let org = *a.org.as_uuid();
    let pending = Uuid::new_v4();
    let missing = Uuid::new_v4();
    // rls-arming: ok owner-only synthetic fixtures; reads and commands use console_rt.
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    for (entity, name) in [(pending, "신청 중 법인"), (missing, "미등록 법인")] {
        let workplace = Uuid::new_v4();
        sqlx::query("INSERT INTO legal_entities (org_id,id,primary_workplace_id,biz_kind,created_change_mode) VALUES ($1,$2,$3,'CORPORATION','MIGRATION')")
            .bind(org).bind(entity).bind(workplace).execute(tx.as_mut()).await.unwrap();
        sqlx::query("INSERT INTO legal_entity_revisions (org_id,legal_entity_id,version,command_id,effective_from,name,change_mode,reason_code,payload_digest,settings_snapshot) VALUES ($1,$2,1,gen_random_uuid(),'2020-01-01',$3,'MIGRATION','CREATE',sha256('x'::bytea),'{}')")
            .bind(org).bind(entity).bind(name).execute(tx.as_mut()).await.unwrap();
        sqlx::query("INSERT INTO workplaces (org_id,id,legal_entity_id,default_branch_id,created_change_mode) VALUES ($1,$2,$3,gen_random_uuid(),'MIGRATION')")
            .bind(org).bind(workplace).bind(entity).execute(tx.as_mut()).await.unwrap();
    }
    let department = Uuid::new_v4();
    sqlx::query("INSERT INTO org_units (org_id,id) VALUES ($1,$2)")
        .bind(org)
        .bind(department)
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query("INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) VALUES ($1,$2,1,gen_random_uuid(),$3,sha256('x'::bytea),'{\"name\":\"본사\",\"kind\":\"department\",\"status\":\"active\"}','{}')")
        .bind(org).bind(department).bind(a.user.as_uuid()).execute(tx.as_mut()).await.unwrap();
    tx.commit().await.unwrap();
    sqlx::query("INSERT INTO business_registrations (org_id,legal_entity_id,brn_pending_reason,created_change_mode) VALUES ($1,$2,'NEW_REGISTRATION_PENDING','MIGRATION')")
        .bind(org).bind(pending).execute(&owner).await.unwrap();
    let hash = publish(&owner, "registration-test", "Test terms", 1).await;
    store
        .accept_terms(&a, "registration-test".into(), hash)
        .await
        .unwrap();

    let p = store.preview(&a).await.unwrap();
    assert!(p.blockers.is_empty(), "{:?}", p.blockers);
    let blocker = p
        .warnings
        .iter()
        .find(|b| b.code == "entity_without_registration")
        .expect("the entity without a registration is listed");
    assert_eq!(blocker.count, Some(1));
    assert_eq!(blocker.remedy, Some("add_registration"));
    assert_eq!(blocker.records.len(), 1);
    assert_eq!(blocker.records[0].id, missing.to_string());
    assert_eq!(blocker.records[0].name, "미등록 법인");
    let checklist = store.checklist(&a).await.unwrap();
    let entity = &checklist.steps[0];
    assert_eq!(
        entity.state,
        console_onboarding_domain::StepState::Attention
    );
    assert_eq!(entity.action, "add_registration");
    assert_eq!(entity.remedy, blocker.remedy);
    assert_eq!(entity.count, blocker.count);

    let registration = Uuid::new_v4();
    sqlx::query("INSERT INTO business_registrations (org_id,id,legal_entity_id,brn_pending_reason,created_change_mode) VALUES ($1,$2,$3,'NEW_REGISTRATION_PENDING','MIGRATION')")
        .bind(org).bind(registration).bind(missing).execute(&owner).await.unwrap();
    let listed = |p: &console_onboarding_domain::Preview| {
        p.warnings
            .iter()
            .any(|w| w.code == "entity_without_registration")
    };
    let fixed = store.preview(&a).await.unwrap();
    assert!(!listed(&fixed), "{:?}", fixed.warnings);
    let checklist = store.checklist(&a).await.unwrap();
    assert_ne!(checklist.steps[0].remedy, Some("add_registration"));
    for (brn, reason) in [
        (Some("0008100009"), None),
        (None, Some("NEW_REGISTRATION_PENDING")),
    ] {
        sqlx::query("UPDATE business_registrations SET brn=$2,brn_pending_reason=$3 WHERE id=$1")
            .bind(registration)
            .bind(brn)
            .bind(reason)
            .execute(&owner)
            .await
            .unwrap();
        assert!(!listed(&store.preview(&a).await.unwrap()));
    }
    // A closed registration is no longer an active registration for this entity.
    sqlx::query("UPDATE business_registrations SET closed_on='2020-01-01' WHERE id=$1")
        .bind(registration)
        .execute(&owner)
        .await
        .unwrap();
    assert!(listed(&store.preview(&a).await.unwrap()));
    sqlx::query("UPDATE business_registrations SET closed_on=NULL WHERE id=$1")
        .bind(registration)
        .execute(&owner)
        .await
        .unwrap();
    sqlx::query(
        "UPDATE business_registrations SET voided_at=now(),void_reason_code='TEST' WHERE id=$1",
    )
    .bind(registration)
    .execute(&owner)
    .await
    .unwrap();
    assert!(listed(&store.preview(&a).await.unwrap()));
    let registration = Uuid::new_v4();
    sqlx::query("INSERT INTO business_registrations (org_id,id,legal_entity_id,brn_pending_reason,created_change_mode) VALUES ($1,$2,$3,'NEW_REGISTRATION_PENDING','MIGRATION')")
    .bind(org)
    .bind(registration)
    .bind(missing)
    .execute(&owner)
    .await
    .unwrap();
    let fixed = store.preview(&a).await.unwrap();
    store.go_live(&a, fixed.digest, false, true).await.unwrap();
    assert_eq!(snapshot(&owner, &a).await.0, "OPERATING");
    sqlx::query(
        "UPDATE business_registrations SET voided_at=now(),void_reason_code='TEST' WHERE id=$1",
    )
    .bind(registration)
    .execute(&owner)
    .await
    .unwrap();
    assert!(!listed(&store.preview(&a).await.unwrap()));
}

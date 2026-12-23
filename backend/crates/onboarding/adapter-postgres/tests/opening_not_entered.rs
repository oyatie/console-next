// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A workplace whose opening date nobody entered is a go-live warning that lists it, never a
//! blocker: someone can enter the real date later.
mod common;
use common::*;
use sqlx::PgPool;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_workplace_whose_opening_date_nobody_entered_is_listed_as_a_warning(owner: PgPool) {
    let (store, a) = tenant(&owner).await;
    let (org, entity) = (*a.org.as_uuid(), Uuid::new_v4());
    let (entered, blank) = (Uuid::new_v4(), Uuid::new_v4());
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO legal_entities (org_id,id,biz_kind,needs_confirmation,created_change_mode) \
         VALUES ($1,$2,'CORPORATION',false,'MIGRATION')",
    )
    .bind(org)
    .bind(entity)
    .execute(tx.as_mut())
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO legal_entity_revisions (org_id,legal_entity_id,version,command_id,effective_from,name, \
           change_mode,reason_code,payload_digest,settings_snapshot) \
         VALUES ($1,$2,1,gen_random_uuid(),'2020-01-01','Opening Co','MIGRATION','CREATE',sha256('x'::bytea),'{}')",
    )
    .bind(org)
    .bind(entity)
    .execute(tx.as_mut())
    .await
    .unwrap();
    for (id, opened) in [(entered, Some("2020-01-01")), (blank, None)] {
        sqlx::query(
            "INSERT INTO workplaces (org_id,id,legal_entity_id,default_branch_id,needs_confirmation,created_change_mode) \
             VALUES ($1,$2,$3,gen_random_uuid(),false,'MIGRATION')",
        )
        .bind(org)
        .bind(id)
        .bind(entity)
        .execute(tx.as_mut())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO workplace_revisions (org_id,workplace_id,version,command_id,effective_from,name,status, \
               opened_on,change_mode,reason_code,payload_digest,settings_snapshot) \
             VALUES ($1,$2,1,gen_random_uuid(),entity_today(),'Site','CONTINUING',$3::date,'MIGRATION','test', \
               sha256('x'::bytea),'{}')",
        )
        .bind(org)
        .bind(id)
        .bind(opened)
        .execute(tx.as_mut())
        .await
        .unwrap();
    }
    tx.commit().await.unwrap();
    let p = store.preview(&a).await.unwrap();
    let code = "workplace_opening_not_entered";
    assert!(
        !p.blockers.iter().any(|i| i.code == code),
        "never a blocker"
    );
    let line = p.warnings.iter().find(|i| i.code == code).expect("listed");
    assert_eq!(line.count, Some(1));
    let listed: Vec<String> = line.records.iter().map(|r| r.id.clone()).collect();
    assert_eq!(listed, [blank.to_string()]);
}

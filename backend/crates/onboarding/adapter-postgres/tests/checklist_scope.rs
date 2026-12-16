// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! A holder whose grants stop at one legal entity reads the setup checklist's counts and people
//! to-dos over that legal entity only; the ops account still reads the whole tenant.
mod common;
use common::*;
use console_onboarding_adapter_postgres::{OnboardingActor, PgOnboardingStore};
use console_onboarding_domain::Checklist;
use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

/// Two legal entities, each with a workplace and a department placed there. A has one person in its department and one
/// without a department; B the same. Returns A and A's department.
async fn two_entities(owner: &PgPool) -> (PgOnboardingStore, OnboardingActor, Uuid, Uuid) {
    let (store, a) = tenant(owner).await;
    let org = *a.org.as_uuid();
    let mut tx = owner.begin().await.unwrap();
    sqlx::query("SET LOCAL session_replication_role = replica")
        .execute(tx.as_mut())
        .await
        .unwrap();
    let mut held = Vec::new();
    for (n, name) in [(0, "A"), (1, "B")] {
        let (entity, workplace, dept) = (Uuid::new_v4(), Uuid::new_v4(), Uuid::new_v4());
        // rls-arming: ok owner-only synthetic setup; the checklist reads through console_rt.
        sqlx::query("INSERT INTO legal_entities (org_id,id,primary_workplace_id,biz_kind,needs_confirmation,created_change_mode) VALUES ($1,$2,$3,'CORPORATION',false,'MIGRATION')")
            .bind(org).bind(entity).bind(workplace).execute(tx.as_mut()).await.unwrap();
        sqlx::query("INSERT INTO legal_entity_revisions (org_id,legal_entity_id,version,command_id,effective_from,name,change_mode,reason_code,payload_digest,settings_snapshot) VALUES ($1,$2,1,gen_random_uuid(),'2020-01-01',$3,'MIGRATION','CREATE',sha256('x'::bytea),'{}')")
            .bind(org).bind(entity).bind(name).execute(tx.as_mut()).await.unwrap();
        sqlx::query("INSERT INTO workplaces (org_id,id,legal_entity_id,needs_confirmation,default_branch_id,created_change_mode) VALUES ($1,$2,$3,false,gen_random_uuid(),'MIGRATION')")
            .bind(org).bind(workplace).bind(entity).execute(tx.as_mut()).await.unwrap();
        sqlx::query("INSERT INTO workplace_revisions (org_id,workplace_id,version,command_id,effective_from,name,status,change_mode,reason_code,payload_digest,settings_snapshot) VALUES ($1,$2,1,gen_random_uuid(),'2020-01-01',$3,'CONTINUING','MIGRATION','CREATE',sha256('x'::bytea),'{}')")
            .bind(org).bind(workplace).bind(name).execute(tx.as_mut()).await.unwrap();
        sqlx::query("INSERT INTO org_units (org_id,id) VALUES ($1,$2)")
            .bind(org)
            .bind(dept)
            .execute(tx.as_mut())
            .await
            .unwrap();
        sqlx::query("INSERT INTO org_unit_revisions (org_id,org_unit_id,version,command_id,actor_id,payload_digest,attributes,receipt) VALUES ($1,$2,1,gen_random_uuid(),$3,sha256('x'::bytea),$4,'{}')")
            .bind(org).bind(dept).bind(a.user.as_uuid()).bind(json!({"name": name, "kind": "department", "status": "active"})).execute(tx.as_mut()).await.unwrap();
        sqlx::query("INSERT INTO org_unit_placements (org_id,org_unit_id,legal_entity_id,workplace_id,valid_from,change_mode,command_id) VALUES ($1,$2,$3,$4,'2020-01-01','MIGRATION',gen_random_uuid())")
            .bind(org).bind(dept).bind(entity).bind(workplace).execute(tx.as_mut()).await.unwrap();
        for (row, unit) in [(n * 2 + 1, Some(dept)), (n * 2 + 2, None)] {
            let id: Uuid = sqlx::query_scalar("INSERT INTO employees (org_id,name,company,position,org_unit_id,employment_status,source_filename,source_sheet,source_row,source_key) VALUES ($1,$2,'Test','Staff',$3,'ACTIVE','fixture.xlsx','Roster',$4,$2) RETURNING id")
                .bind(org).bind(format!("{name}{row}")).bind(unit).bind(row).fetch_one(tx.as_mut()).await.unwrap();
            sqlx::query("INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,command_id) VALUES ($1,$2,$3,$4,'2020-01-01','MIGRATION',gen_random_uuid())")
                .bind(org).bind(id).bind(entity).bind(workplace).execute(tx.as_mut()).await.unwrap();
        }
        held.push((entity, dept));
    }
    tx.commit().await.unwrap();
    (store, a, held[0].0, held[0].1)
}

/// An HR holder granted HR basics and org reading over one legal entity (`kind` LEGAL_ENTITY) or one department
/// (`kind` DEPARTMENT) only, from setup.
async fn scoped(owner: &PgPool, a: &OnboardingActor, kind: &str, node: Uuid) -> OnboardingActor {
    let holder = hr(owner, a).await;
    let role = Uuid::new_v4();
    // rls-arming: ok synthetic scoped grant, evaluated through the live grant loader.
    sqlx::query("INSERT INTO access_roles (org_id,id,name_ko,status,version,created_by) VALUES ($1,$2,'Test scoped HR','ACTIVE',1,$3)").bind(a.org.as_uuid()).bind(role).bind(a.user.as_uuid()).execute(owner).await.unwrap();
    sqlx::query("INSERT INTO access_role_versions (org_id,role_id,version,name_ko,status,change_mode,created_by) VALUES ($1,$2,1,'Test scoped HR','ACTIVE','SETUP',$3)").bind(a.org.as_uuid()).bind(role).bind(a.user.as_uuid()).execute(owner).await.unwrap();
    for (domain, levels) in [("hr_basic", vec!["view", "edit"]), ("org", vec!["view"])] {
        sqlx::query("INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) VALUES ($1,$2,1,$3,$4)").bind(a.org.as_uuid()).bind(role).bind(domain).bind(levels).execute(owner).await.unwrap();
    }
    let department = kind == "DEPARTMENT";
    sqlx::query("INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,legal_entity_id,org_unit_id,valid_from,effective_in_setup,change_mode,reason_code,granted_by) VALUES ($1,$2,$3,$4,$5,$6,now() - interval '1 day',true,'SETUP','TEST',$7)")
        .bind(a.org.as_uuid()).bind(holder.user.as_uuid()).bind(role).bind(kind)
        .bind((!department).then_some(node)).bind(department.then_some(node))
        .bind(a.user.as_uuid()).execute(owner).await.unwrap();
    holder
}

/// people, entities, workplaces, departments, and the org step's people without a department.
fn shown(c: &Checklist) -> (i64, i64, i64, i64, Option<i64>) {
    let counts = c.steps[0].counts;
    let org = c.steps.iter().find(|s| s.key == "org").unwrap();
    (
        c.summary.people,
        counts.entities,
        counts.workplaces,
        counts.units,
        org.count,
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_legal_entity_holder_counts_its_own_legal_entity_and_people_only(owner: PgPool) {
    let (store, ops, a, _) = two_entities(&owner).await;
    assert_eq!(
        shown(&store.checklist(&ops).await.unwrap()),
        (4, 2, 2, 2, Some(2)),
        "the ops account reads the whole tenant"
    );
    let holder = scoped(&owner, &ops, "LEGAL_ENTITY", a).await;
    assert_eq!(
        shown(&store.checklist(&holder).await.unwrap()),
        (2, 1, 1, 1, Some(1)),
        "B's legal entity, workplace, department and people are neither counted nor a to-do"
    );
}

/// A department holder's checklist stands on the legal entity and workplace its department is placed at: it counts
/// them, the department and its people, and still opens on registering one person.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_holder_counts_the_place_its_department_sits_at(owner: PgPool) {
    let (store, ops, _, department) = two_entities(&owner).await;
    let holder = scoped(&owner, &ops, "DEPARTMENT", department).await;
    let checklist = store.checklist(&holder).await.unwrap();
    assert_eq!(shown(&checklist), (1, 1, 1, 1, Some(1)));
    let employees = checklist
        .steps
        .iter()
        .find(|s| s.key == "employees")
        .unwrap();
    assert_eq!(employees.action, "register_employee");
}

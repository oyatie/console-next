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

/// Two legal entities, each with a workplace and a department placed there, and no business registration yet. Each has
/// a person in its department, one without a department, and one in its department with no legal entity or workplace
/// assignment (reached through the department only). Returns A and A's department.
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
        for (row, unit, assigned) in [
            (n * 3 + 1, Some(dept), true),
            (n * 3 + 2, None, true),
            (n * 3 + 3, Some(dept), false),
        ] {
            let id: Uuid = sqlx::query_scalar("INSERT INTO employees (org_id,name,company,position,org_unit_id,employment_status,source_filename,source_sheet,source_row,source_key) VALUES ($1,$2,'Test','Staff',$3,'ACTIVE','fixture.xlsx','Roster',$4,$2) RETURNING id")
                .bind(org).bind(format!("{name}{row}")).bind(unit).bind(row).fetch_one(tx.as_mut()).await.unwrap();
            if assigned {
                sqlx::query("INSERT INTO employment_assignments (org_id,employee_id,legal_entity_id,workplace_id,valid_from,cause,command_id) VALUES ($1,$2,$3,$4,'2020-01-01','MIGRATION',gen_random_uuid())")
                    .bind(org).bind(id).bind(entity).bind(workplace).execute(tx.as_mut()).await.unwrap();
            }
        }
        held.push((entity, dept));
    }
    tx.commit().await.unwrap();
    (store, a, held[0].0, held[0].1)
}

/// A role reading `lines`, granted to `holder` over `kind` (TENANT, LEGAL_ENTITY or DEPARTMENT) from setup.
async fn grant(
    owner: &PgPool,
    a: &OnboardingActor,
    holder: &OnboardingActor,
    lines: &[(&str, &[&str])],
    kind: &str,
    node: Option<Uuid>,
) {
    let role = Uuid::new_v4();
    // rls-arming: ok synthetic grant, evaluated through the live grant loader.
    sqlx::query("INSERT INTO access_roles (org_id,id,name_ko,status,version,created_by) VALUES ($1,$2,$4,'ACTIVE',1,$3)").bind(a.org.as_uuid()).bind(role).bind(a.user.as_uuid()).bind(format!("Test role {role}")).execute(owner).await.unwrap();
    sqlx::query("INSERT INTO access_role_versions (org_id,role_id,version,name_ko,status,change_mode,created_by) VALUES ($1,$2,1,$4,'ACTIVE','SETUP',$3)").bind(a.org.as_uuid()).bind(role).bind(a.user.as_uuid()).bind(format!("Test role {role}")).execute(owner).await.unwrap();
    for (domain, levels) in lines {
        sqlx::query("INSERT INTO access_role_lines (org_id,role_id,version,domain,levels) VALUES ($1,$2,1,$3,$4)").bind(a.org.as_uuid()).bind(role).bind(domain).bind(levels).execute(owner).await.unwrap();
    }
    let (entity, unit) = if kind == "DEPARTMENT" {
        (None, node)
    } else {
        (node, None)
    };
    sqlx::query("INSERT INTO access_grants (org_id,account_id,role_id,scope_kind,legal_entity_id,org_unit_id,valid_from,effective_in_setup,change_mode,reason_code,granted_by) VALUES ($1,$2,$3,$4,$5,$6,now() - interval '1 day',true,'SETUP','TEST',$7)")
        .bind(a.org.as_uuid()).bind(holder.user.as_uuid()).bind(role).bind(kind).bind(entity).bind(unit)
        .bind(a.user.as_uuid()).execute(owner).await.unwrap();
}

const HR: &[(&str, &[&str])] = &[("hr_basic", &["view", "edit"]), ("org", &["view"])];

/// What Home shows: people, unplaced, legal entities, workplaces, departments, the legal entity step's count (legal
/// entities without a business registration, from the records) and the org step's remedy and count.
#[derive(Debug, PartialEq)]
struct Shown {
    people: i64,
    unplaced: i64,
    entities: i64,
    workplaces: i64,
    units: i64,
    unregistered: Option<i64>,
    org: (Option<&'static str>, Option<i64>),
}

fn shown(c: &Checklist) -> Shown {
    let step = |key: &str| c.steps.iter().find(|s| s.key == key).unwrap();
    let counts = c.steps[0].counts;
    Shown {
        people: c.summary.people,
        unplaced: c.summary.unplaced,
        entities: counts.entities,
        workplaces: counts.workplaces,
        units: counts.units,
        unregistered: step("entity").count,
        org: (step("org").remedy, step("org").count),
    }
}

fn go_live(c: &Checklist) -> String {
    format!(
        "{:?}",
        c.steps
            .iter()
            .find(|s| s.key == "golive")
            .map(|s| (&s.state, s.remedy, s.count))
    )
}

const ONE: Shown = Shown {
    people: 3,
    unplaced: 1,
    entities: 1,
    workplaces: 1,
    units: 1,
    unregistered: Some(1),
    org: (Some("assign_department"), Some(1)),
};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_legal_entity_holder_counts_its_own_legal_entity_and_people_only(owner: PgPool) {
    let (store, ops, a, _) = two_entities(&owner).await;
    let whole = store.checklist(&ops).await.unwrap();
    assert_eq!(
        shown(&whole),
        Shown {
            people: 6,
            unplaced: 2,
            entities: 2,
            workplaces: 2,
            units: 2,
            unregistered: Some(2),
            org: (Some("assign_department"), Some(2))
        },
        "the ops account reads the whole tenant"
    );
    let holder = hr(&owner, &ops).await;
    grant(&owner, &ops, &holder, HR, "LEGAL_ENTITY", Some(a)).await;
    let mine = store.checklist(&holder).await.unwrap();
    assert_eq!(
        shown(&mine),
        ONE,
        "B's legal entity, workplace, department and people are neither counted nor a to-do"
    );
    assert_eq!(
        go_live(&mine),
        go_live(&whole),
        "go-live is the whole tenant's step"
    );
    // The codes for everybody are issued over the whole company, so only its account is offered them.
    let logins = |c: &Checklist| {
        c.steps
            .iter()
            .find(|s| s.key == "logins")
            .map(|s| (s.remedy, s.count))
    };
    assert_eq!(logins(&whole), Some((Some("hand_out_logins"), Some(6))));
    assert_eq!(logins(&mine), None);
}

/// A grant over the tenant in another domain (here settings) does not widen what HR basics over one legal entity
/// counts: the people follow the HR grant, as the roster does.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_grant_in_another_domain_does_not_widen_the_counts(owner: PgPool) {
    let (store, ops, a, _) = two_entities(&owner).await;
    let holder = hr(&owner, &ops).await;
    grant(&owner, &ops, &holder, HR, "LEGAL_ENTITY", Some(a)).await;
    grant(
        &owner,
        &ops,
        &holder,
        &[("settings", &["view"])],
        "TENANT",
        None,
    )
    .await;
    assert_eq!(shown(&store.checklist(&holder).await.unwrap()), ONE);
}

/// A department holder's checklist stands on the legal entity and workplace its department is placed at: it counts
/// them, the department and its people, and still opens on registering one person.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_holder_counts_the_place_its_department_sits_at(owner: PgPool) {
    let (store, ops, _, department) = two_entities(&owner).await;
    let holder = hr(&owner, &ops).await;
    grant(&owner, &ops, &holder, HR, "DEPARTMENT", Some(department)).await;
    let checklist = store.checklist(&holder).await.unwrap();
    assert_eq!(
        shown(&checklist),
        Shown {
            people: 2,
            unplaced: 1,
            entities: 1,
            workplaces: 1,
            units: 1,
            unregistered: Some(1),
            org: (None, Some(1))
        }
    );
    let employees = checklist
        .steps
        .iter()
        .find(|s| s.key == "employees")
        .unwrap();
    assert_eq!(employees.action, "register_employee");
}

/// A tenant-wide HR reader holding no org grant still counts the whole tenant's structure: a domain held nowhere
/// follows the other one rather than counting nothing.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_tenant_wide_hr_reader_without_org_grants_reads_the_whole_tenant(owner: PgPool) {
    let (store, ops, _, _) = two_entities(&owner).await;
    let holder = hr(&owner, &ops).await;
    grant(
        &owner,
        &ops,
        &holder,
        &[("hr_basic", &["view"])],
        "TENANT",
        None,
    )
    .await;
    assert_eq!(
        shown(&store.checklist(&holder).await.unwrap()),
        shown(&store.checklist(&ops).await.unwrap())
    );
}

/// A viewer holding neither org nor HR grants (here settings over the tenant) reads the checklist over what its
/// grants reach, not an empty tenant.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_viewer_without_org_or_hr_grants_reads_what_its_grants_reach(owner: PgPool) {
    let (store, ops, _, _) = two_entities(&owner).await;
    let holder = hr(&owner, &ops).await;
    grant(
        &owner,
        &ops,
        &holder,
        &[("settings", &["view"])],
        "TENANT",
        None,
    )
    .await;
    assert_eq!(
        shown(&store.checklist(&holder).await.unwrap()),
        shown(&store.checklist(&ops).await.unwrap())
    );
}

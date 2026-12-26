// SPDX-License-Identifier: LicenseRef-Proprietary
//! Who is told of a request is who finds it in their approvals list, wherever the person works.
use crate::{moved::TRANSFER, people, support::role_pool, world::*};
use console_kernel_core::{BranchId, OrgId, UserId};
use console_leave_adapter_postgres::{PgLeaveError, decisions::readers};
use console_platform_db::with_org_conn;
use sqlx::PgPool;
use uuid::Uuid;

/// Product under Plant, a department that is the one placed at the workplace.
const NEST: [&str; 5] = [
    "INSERT INTO org_units (org_id, id) VALUES ($1, gen_random_uuid())",
    "INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
     SELECT u.org_id, u.id, 1, gen_random_uuid(), r.actor_id, r.payload_digest, r.attributes || '{\"name\": \"Plant\"}', '{}' \
       FROM org_units u JOIN org_unit_revisions r ON r.org_id = u.org_id AND r.attributes->>'name' = 'Product' \
      WHERE u.org_id = $1 AND NOT EXISTS (SELECT 1 FROM org_unit_revisions o WHERE o.org_unit_id = u.id)",
    "UPDATE org_unit_placements p SET valid_to = '2020-01-02' FROM org_unit_revisions r \
      WHERE p.org_id = $1 AND r.org_unit_id = p.org_unit_id AND r.attributes->>'name' = 'Product'",
    "INSERT INTO org_unit_placements (org_id, org_unit_id, legal_entity_id, workplace_id, valid_from, change_mode, command_id) \
     SELECT r.org_id, r.org_unit_id, w.legal_entity_id, w.id, '2020-01-01', 'MIGRATION', gen_random_uuid() \
       FROM org_unit_revisions r JOIN workplaces w ON w.org_id = r.org_id WHERE r.org_id = $1 AND r.attributes->>'name' = 'Plant'",
    "INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
     SELECT r.org_id, r.org_unit_id, 2, gen_random_uuid(), r.actor_id, r.payload_digest, \
            r.attributes || jsonb_build_object('parent_id', p.org_unit_id), '{}' \
       FROM org_unit_revisions r JOIN org_unit_revisions p ON p.org_id = r.org_id AND p.attributes->>'name' = 'Plant' \
      WHERE r.org_id = $1 AND r.attributes->>'name' = 'Product'",
];

async fn ask(rt: PgPool, accounts: Vec<Uuid>, request: Uuid) -> Vec<(Uuid, Uuid)> {
    with_org_conn::<_, _, PgLeaveError>(&rt, OrgId::one(), move |tx| {
        Box::pin(async move { readers(tx, OrgId::one(), &accounts, &[request]).await })
    })
    .await
    .unwrap()
}

async fn unit(w: &World, name: &str) -> Uuid {
    sqlx::query_scalar("SELECT DISTINCT org_unit_id FROM org_unit_revisions WHERE org_id = $1 AND attributes->>'name' = $2")
        .bind(OrgId::one().as_uuid())
        .bind(name)
        .fetch_one(&w.owner)
        .await
        .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_request_is_told_to_exactly_those_whose_list_holds_it(owner: PgPool) {
    let w = world(owner).await;
    let request = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let request_id = Uuid::parse_str(request.trim_start_matches("leave:")).unwrap();
    let workplace: Uuid = one(&w.owner, "SELECT id FROM workplaces WHERE org_id = $1").await;
    let entity = one(&w.owner, "SELECT id FROM legal_entities WHERE org_id = $1").await;
    let mut accounts = vec![
        ("teammate", w.teammate.clone()),
        ("lead", w.lead.clone()),
        ("tenant", w.approver("tenant", &Scope::Tenant).await),
        ("entity", w.approver("entity", &Scope::Entity(entity)).await),
        ("hq", w.approver("hq", &Scope::Workplace(workplace)).await),
    ];
    for name in ["Product", "Sales"] {
        let scope = Scope::Unit(unit(&w, name).await);
        accounts.push((name, w.approver(name, &scope).await));
    }
    let root = UserId::new();
    sqlx::query("INSERT INTO users (id, display_name, roles, org_id) VALUES ($1, 'root', '{SUPER_ADMIN}', $2)")
        .bind(root.as_uuid())
        .bind(OrgId::one().as_uuid())
        .execute(&w.owner)
        .await
        .unwrap();
    people::bind_user_to_distinct_person(&w.owner, root).await;
    let hq: Uuid = one(&w.owner, "SELECT id FROM branches WHERE org_id = $1").await;
    let branches = vec![BranchId::from_uuid(hq)];
    let token = token(&w.owner, &w.keys, root, "SUPER_ADMIN", branches).await;
    accounts.push(("root", token));
    let rt = role_pool(&w.owner, "console_rt").await;

    let placed: [(&str, &[&str], &[&str]); 4] = [
        (
            "no placed department",
            &[],
            &["lead", "tenant", "entity", "hq", "root"],
        ),
        (
            "in Product",
            &["placed"],
            &["lead", "tenant", "entity", "hq", "Product", "root"],
        ),
        (
            "in Product under Plant",
            &NEST,
            &["lead", "tenant", "entity", "hq", "Product", "Plant", "root"],
        ),
        (
            "moved to the Annex",
            &TRANSFER,
            &["lead", "tenant", "entity", "root"],
        ),
    ];
    for (place, steps, expected) in placed {
        for sql in steps {
            if *sql == "placed" {
                place_units(&w.owner).await;
            } else {
                set(&w.owner, sql).await;
            }
        }
        if place == "in Product under Plant" {
            let scope = Scope::Unit(unit(&w, "Plant").await);
            accounts.push(("Plant", w.approver("Plant", &scope).await));
        }
        let mut lists = Vec::new();
        for (name, token) in &accounts {
            if w.pending(token).await.contains(&request) {
                lists.push(*name);
            }
        }
        let all: Vec<(Uuid, String)> =
            sqlx::query_as("SELECT id, display_name FROM users WHERE org_id = $1")
                .bind(OrgId::one().as_uuid())
                .fetch_all(&w.owner)
                .await
                .unwrap();
        let ids: Vec<Uuid> = all.iter().map(|(id, _)| *id).collect();
        let told = ask(rt.clone(), ids, request_id).await;
        let mut told: Vec<&str> = told
            .iter()
            .map(|(account, _)| all.iter().find(|(id, _)| id == account).unwrap().1.as_str())
            .map(|name| if name == "TeamLead" { "lead" } else { name })
            .collect();
        let of = |names: &[&str]| {
            let mut names: Vec<_> = names.iter().map(|name| (*name).to_owned()).collect();
            names.sort();
            names
        };
        told.retain(|name| *name != "Requester");
        assert_eq!(
            (of(&lists), of(&told)),
            (of(expected), of(expected)),
            "{place}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_account_deactivated_while_the_others_are_asked_is_left_out_alone(owner: PgPool) {
    let w = world(owner).await;
    let request = w
        .request(&w.requester, "2026-07-06", "2026-07-06", None)
        .await;
    let request = Uuid::parse_str(request.trim_start_matches("leave:")).unwrap();
    let mut accounts = Vec::new();
    for name in ["stays", "gone", "gone too"] {
        let (user, _) = w.unlinked_approver(name, &Scope::Tenant).await;
        accounts.push(*user.as_uuid());
    }
    let rt = role_pool(&w.owner, "console_rt").await;
    // The departments are read once, after the accounts were listed and the first of them was let in.
    let mut held = w.owner.begin().await.unwrap();
    sqlx::query("LOCK TABLE org_unit_revisions IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *held)
        .await
        .unwrap();
    let asking = tokio::spawn(ask(rt, accounts.clone(), request));
    assert!(waits_for(&w, "org_unit_revisions", 500).await);
    sqlx::query("UPDATE users SET is_active = false WHERE id = ANY($1)")
        .bind(&accounts[1..])
        .execute(&mut *held)
        .await
        .unwrap();
    held.commit().await.unwrap();
    let told = asking.await.unwrap();
    assert!(told.contains(&(accounts[0], request)));
    assert!(told.len() < accounts.len(), "{told:?}");
}

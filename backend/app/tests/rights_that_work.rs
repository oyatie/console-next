// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! The role editor and the grant form offer what the server's list of enforced lines says. Here
//! each line is held alone by an account of its own at the company, a legal entity, a workplace and
//! a department, and its doors are opened through the served router: a line opens something exactly
//! at the scope kinds the list names, and nothing without the line.
#[path = "rights_that_work/account_management.rs"]
mod account_management;
#[path = "rights_that_work/doors.rs"]
mod doors;
#[path = "support/go_live.rs"]
mod go_live;
#[path = "rights_that_work/kept_documents.rs"]
mod kept_documents;
#[path = "rights_that_work/rows.rs"]
mod rows;
#[path = "support/http.rs"]
mod support;
#[path = "rights_that_work/what_the_page_is_told.rs"]
mod what_the_page_is_told;
#[path = "rights_that_work/where_a_move_ends.rs"]
mod where_a_move_ends;
#[path = "rights_that_work/where_a_unit_lies.rs"]
mod where_a_unit_lies;
#[path = "scope_ax5/world.rs"]
mod world;

use console_app::{AppState, DatabaseDependency, build_router};
use console_kernel_core::UserId;
use console_platform_authz::access::{Domain, enforced};
use http::StatusCode;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::BTreeMap;
use support::{Ctx, add_user, app_config, keys, role_pool, token};
use uuid::Uuid;
use world::World;

const RELEASED: &str = "integrity-findings,audit-export,payroll-exports,leave-approval-grants,\
     org-head-appointments,org-unit-reactivate";

/// A new account holding `lines` in one role over `node`.
async fn holder(w: &World, lines: &[&str], kind: &str, node: &str) -> UserId {
    let user = add_user(&w.pool, w.org, &[]).await;
    also_holds(w, user, lines, kind, node).await;
    user
}

/// One more role with `lines` for `user`, over `node`. `None` where the server offers none of them there.
async fn also_holds(
    w: &World,
    user: UserId,
    lines: &[&str],
    kind: &str,
    node: &str,
) -> Option<Uuid> {
    let mut by_domain = BTreeMap::<&str, Vec<&str>>::new();
    for (domain, level) in lines.iter().filter_map(|line| line.split_once(':')) {
        let offered = serde_json::from_value::<Domain>(json!(domain))
            .unwrap()
            .offered();
        let levels = by_domain.entry(domain).or_default();
        // A stored line always carries view where its domain has one, as the role editor writes it.
        for level in [level, "view"] {
            if offered.iter().any(|l| l.as_str() == level) && !levels.contains(&level) {
                levels.push(level);
            }
        }
    }
    by_domain.retain(|_, levels| !levels.is_empty());
    if by_domain.is_empty() {
        return None;
    }
    let (role, ops) = (Uuid::new_v4(), *w.ops.user.as_uuid());
    sqlx::query("INSERT INTO access_roles(org_id,id,name_ko,status,version,created_by) VALUES($1,$2,$2::text,'ACTIVE',1,$3)")
        .bind(w.org).bind(role).bind(ops).execute(&w.pool).await.unwrap();
    sqlx::query("INSERT INTO access_role_versions(org_id,role_id,version,name_ko,status,change_mode,created_by) VALUES($1,$2,1,$2::text,'ACTIVE','SETUP',$3)")
        .bind(w.org).bind(role).bind(ops).execute(&w.pool).await.unwrap();
    for (domain, levels) in by_domain {
        sqlx::query("INSERT INTO access_role_lines(org_id,role_id,version,domain,levels) VALUES($1,$2,1,$3,$4)")
            .bind(w.org).bind(role).bind(domain).bind(&levels).execute(&w.pool).await.unwrap();
    }
    give(w, user, role, kind, node, false).await;
    Some(role)
}

/// Gives `user` a stored role over `node`; `ended` an hour ago or with no end.
async fn give(w: &World, user: UserId, role: Uuid, kind: &str, node: &str, ended: bool) {
    // rls-arming: ok the owner writes a scope the API refuses for some lines, to see what it opens.
    sqlx::query(
        "INSERT INTO access_grants(org_id,account_id,role_id,scope_kind,legal_entity_id,workplace_id,\
         org_unit_id,valid_from,valid_to,effective_in_setup,change_mode,reason_code,granted_by) \
         SELECT $1,$2,$3,$4,CASE $4 WHEN 'LEGAL_ENTITY' THEN $5::uuid END,CASE $4 WHEN 'WORKPLACE' THEN $5::uuid END,\
         CASE $4 WHEN 'DEPARTMENT' THEN $5::uuid END,now()-interval '1 day',\
         CASE WHEN $7 THEN now()-interval '1 hour' END,true,'SETUP','TEST',$6",
    )
    .bind(w.org).bind(user.as_uuid()).bind(role).bind(kind).bind(node).bind(w.ops.user.as_uuid()).bind(ended)
    .execute(&w.pool).await.unwrap();
}

/// The company, and a legal entity, a workplace and a department of it, each inside the one before.
fn nodes(w: &World) -> [(&'static str, String); 4] {
    [
        ("TENANT", w.org.to_string()),
        ("LEGAL_ENTITY", w.le_a.clone()),
        ("WORKPLACE", w.wp_a.clone()),
        ("DEPARTMENT", w.dept_x.clone()),
    ]
}

/// The served router, and the keys its tokens are signed with.
struct Served {
    service: axum::Router,
    keys: (String, String),
}

impl Served {
    async fn new(w: &World) -> Self {
        let keys = keys();
        let state = AppState::new(
            app_config(&keys, [("CONSOLE_RELEASE_TOGGLES", RELEASED.to_owned())]),
            DatabaseDependency::Postgres(role_pool(&w.pool, "console_rt", None).await),
        )
        .unwrap()
        .with_leave_command_database(role_pool(&w.pool, "console_leave_cmd", None).await);
        let service = build_router(state);
        Self { service, keys }
    }

    /// A new account holding `lines` over `node`, signed in.
    async fn holder(&self, w: &World, lines: &[&str], kind: &str, node: &str) -> Ctx {
        let user = holder(w, lines, kind, node).await;
        self.signed_in(w, user, &[]).await
    }

    async fn signed_in(&self, w: &World, user: UserId, roles: &[&str]) -> Ctx {
        Ctx {
            service: self.service.clone(),
            token: token(&w.pool, &self.keys, w.org, user, roles).await,
            org: w.org,
            user,
            key: std::cell::Cell::new(Uuid::nil()),
        }
    }
}

/// Doors the server opens at a scope the role editor does not offer, and why.
const OPEN_AND_NOT_OFFERED: [(&str, &str, &str); 2] = [
    (
        "org:edit",
        "DEPARTMENT",
        "the list of changes is read at a workplace or above",
    ),
    (
        "org:approve",
        "DEPARTMENT",
        "the list of changes is read at a workplace or above",
    ),
];

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_line_opens_something_exactly_where_the_list_says_and_nothing_without_it(pool: PgPool) {
    let w = world::world(pool).await;
    for module in ["evaluation", "integrity"] {
        sqlx::query("INSERT INTO tenant_module_enrollments(org_id,module_key,enabled,change_ref) VALUES($1,$2,true,'test') ON CONFLICT DO NOTHING")
            .bind(w.org).bind(module).execute(&w.pool).await.unwrap();
    }
    let doors = doors::doors(&w, &rows::rows(&w).await);
    let served = Served::new(&w).await;

    let listed: BTreeMap<String, Vec<String>> = Domain::ALL
        .into_iter()
        // The lines of modules only some customers have are compared with the code, not opened here.
        .filter(|d| {
            doors
                .iter()
                .any(|x| x.line.split(':').next() == Some(d.as_str()))
        })
        .flat_map(|d| {
            enforced(d).map(move |(level, kinds)| {
                let kinds = kinds.iter().map(|k| k.as_str().to_owned()).collect();
                (format!("{}:{}", d.as_str(), level.as_str()), kinds)
            })
        })
        .collect();

    let mut opened = BTreeMap::<String, Vec<String>>::new();
    let mut seen = String::new();
    let lines: std::collections::BTreeSet<_> = doors.iter().map(|d| d.line).collect();
    for line in lines {
        let of_line: Vec<&doors::Door> = doors.iter().filter(|d| d.line == line).collect();
        let with = of_line[0].with;
        let (domain, level) = line.split_once(':').unwrap();
        // Without the line its holder still has what the line carries: reading its domain.
        let reading = if level == "view" {
            String::new()
        } else {
            format!("{domain}:view")
        };
        let entry = opened.entry(line.to_owned()).or_default();
        for (kind, node) in nodes(&w) {
            let mut holders = Vec::new();
            for held in [line, reading.as_str()] {
                let lines: Vec<&str> = with.iter().copied().chain([held]).collect();
                holders.push(served.holder(&w, &lines, kind, &node).await);
            }
            let mut opens = false;
            for d in &of_line {
                let with = answer(&holders[0], d).await;
                let without = answer(&holders[1], d).await;
                let refused = with.0 == StatusCode::FORBIDDEN && with.1.as_str() != d.later;
                opens |= !refused && with != without;
                seen += &format!(
                    "{line} {kind} {} {}\n  {with:?}\n  {without:?}\n",
                    d.method, d.uri
                );
            }
            if opens {
                entry.push(kind.to_owned());
            }
        }
    }
    for (line, kind, _) in OPEN_AND_NOT_OFFERED {
        let kinds = opened.get_mut(line).unwrap();
        assert!(
            kinds.iter().any(|k| k == kind),
            "{line} at {kind} opens nothing any more"
        );
        kinds.retain(|k| k != kind);
    }
    assert_eq!(opened, listed, "\n{seen}");
}

/// What one request answers: a refusal by its code, an answer by its content.
async fn answer(web: &Ctx, d: &doors::Door) -> (StatusCode, Value) {
    let (status, body) = web.call(d.method, &d.uri, d.body.clone()).await;
    assert!(
        !status.is_server_error(),
        "{} {} {}: {status} {body}",
        d.line,
        d.method,
        d.uri
    );
    let told = if status.is_success() {
        body
    } else {
        body["error"]["code"].clone()
    };
    (status, told)
}

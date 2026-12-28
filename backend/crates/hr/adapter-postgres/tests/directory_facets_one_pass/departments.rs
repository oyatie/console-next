// SPDX-License-Identifier: LicenseRef-Proprietary
//! The places beside the employee list: each count is what choosing that place lists, whatever is
//! chosen now, and a department takes the teams under it.

use console_hr_adapter_postgres::directory::read_facets::EmployeeFacets;
use console_kernel_core::{BranchScope, OrgId};
use console_platform_authz::{Principal, Role};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};
use uuid::Uuid;

use crate::support::{Tenant, query, tenant, user};
use crate::world::{World, seed, world, world_count};

pub(crate) struct Tree {
    pub(crate) division: Uuid,
    pub(crate) team: Uuid,
    other: Uuid,
}

fn unit(w: &World, id: Uuid, name: &str, kind: &str, parent: Option<Uuid>) -> String {
    let (org, actor) = (w.org, w.actor.as_uuid());
    let parent = parent.map(|p| p.to_string()).unwrap_or_default();
    format!(
        "INSERT INTO org_units (org_id, id) VALUES ('{org}', '{id}'); \
         INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, \
           payload_digest, attributes, receipt) VALUES ('{org}', '{id}', 1, gen_random_uuid(), \
           '{actor}', decode(repeat('00', 32), 'hex'), jsonb_build_object('name', '{name}', \
           'kind', '{kind}', 'parent_id', NULLIF('{parent}', '')), '{{}}');"
    )
}

/// The unit that is the first workplace.
fn plant(w: &World, site: Uuid) -> String {
    let (org, entity, workplace) = (w.org, w.entities[0], w.workplaces[0]);
    unit(w, site, "Plant", "site", None)
        + &format!(
            "INSERT INTO org_unit_placements (org_id, org_unit_id, legal_entity_id, workplace_id, \
               represents_workplace, valid_from, change_mode, command_id) VALUES ('{org}', \
               '{site}', '{entity}', '{workplace}', true, '2020-01-01', 'MIGRATION', \
               gen_random_uuid());"
        )
}

/// A division with two teams at the first workplace, and people 0..7 spread over them.
pub(crate) async fn tree(pool: &PgPool, w: &World) -> Tree {
    let [site, division, team, other] = std::array::from_fn(|_| Uuid::new_v4());
    let mut sql = plant(w, site);
    for (id, name, kind, parent) in [
        (division, "Sales Division", "department", site),
        (team, "Sales 1", "department", division),
        (other, "Sales 2", "team", division),
    ] {
        sql.push_str(&unit(w, id, name, kind, Some(parent)));
    }
    for (n, unit) in [division, team, team, team, site, other, other]
        .into_iter()
        .enumerate()
    {
        sql.push_str(&format!(
            "UPDATE employees SET org_unit_id = '{unit}', org_unit = 'x', hire_on = '2024-01-0{0}', \
               hire_date = '2024-01-0{0}' WHERE id = '{1}';",
            n + 1,
            w.people[n]
        ));
    }
    // An older placement holds the department's id where its name belongs.
    sql.push_str(&format!(
        "UPDATE employees SET org_unit_id = NULL, org_unit = '{team}' WHERE id = '{}';",
        w.people[7]
    ));
    seed(pool, sql).await;
    Tree {
        division,
        team,
        other,
    }
}

async fn facets(t: &Tenant, reader: &Principal, q: &Value) -> EmployeeFacets {
    (t.hr.employee_facets(reader.clone(), query(q.clone())).await).unwrap()
}

pub(crate) async fn listed(t: &Tenant, reader: &Principal, q: &Value) -> i64 {
    (t.hr.list_employees(reader.clone(), query(q.clone())).await)
        .unwrap()
        .total
}

pub(crate) fn reader(w: &World) -> Principal {
    Principal::new(
        w.actor,
        OrgId::from_uuid(w.org),
        BTreeSet::from([Role::SuperAdmin]),
        BranchScope::All,
    )
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_place_counts_what_choosing_it_lists(pool: PgPool) {
    let t = tenant(&pool).await;
    let actor = user(&pool, t.org, None).await;
    let w = world(&pool, t.org, actor).await;
    let of = tree(&pool, &w).await;
    let me = reader(&w);

    let plain = facets(&t, &me, &json!({ "with_departments": true })).await;
    let departments = plain.departments.unwrap();
    let read: Vec<_> = (departments.iter())
        .map(|d| (d.name.as_str(), d.id, d.parent_id, d.workplace_id, d.count))
        .collect();
    let at = Some(w.workplaces[0]);
    assert_eq!(
        read,
        [
            ("Sales 1", of.team, Some(of.division), at, 4),
            ("Sales 2", of.other, Some(of.division), at, 2),
            ("Sales Division", of.division, None, at, 7),
        ]
    );
    assert!(facets(&t, &me, &json!({})).await.departments.is_none());

    // Whatever is chosen now, each count is the length of the list its place gives.
    let mut checked = 0;
    for chosen in [
        json!({}),
        json!({ "org_unit_id": of.team, "include_sub_units": true }),
        json!({ "workplace_id": w.workplaces[1] }),
        json!({ "legal_entity_id": w.entities[1] }),
    ] {
        for other in [
            json!({}),
            json!({ "status": "ACTIVE,ON_LEAVE" }),
            json!({ "search": "P1" }),
            json!({ "identity_review_required": true }),
        ] {
            let mut now = chosen.clone();
            now["with_departments"] = true.into();
            now.as_object_mut()
                .unwrap()
                .extend(other.as_object().unwrap().clone());
            let counts = facets(&t, &me, &now).await;
            assert_eq!(counts.total, listed(&t, &me, &now).await, "{now}");
            let departments = counts.departments.unwrap();
            let places = (counts.legal_entity.iter().map(|c| ("legal_entity_id", c)))
                .chain(counts.workplace.iter().map(|c| ("workplace_id", c)))
                .filter_map(|(key, c)| Some((json!({ key: c.value.as_ref()? }), c.count)))
                .chain(departments.iter().map(|d| {
                    let place = json!({ "org_unit_id": d.id, "include_sub_units": true });
                    (place, d.count)
                }));
            for (mut place, count) in places {
                place
                    .as_object_mut()
                    .unwrap()
                    .extend(other.as_object().unwrap().clone());
                assert_eq!(count, listed(&t, &me, &place).await, "{place} beside {now}");
                checked += 1;
            }
        }
    }
    assert!(checked > 40, "{checked}");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_alone_lists_its_direct_members_and_a_hire_date_takes_both_ends(pool: PgPool) {
    let t = tenant(&pool).await;
    let actor = user(&pool, t.org, None).await;
    let w = world(&pool, t.org, actor).await;
    let of = tree(&pool, &w).await;
    let me = reader(&w);
    let today: String = sqlx::query_scalar("SELECT entity_today()::text")
        .fetch_one(&pool)
        .await
        .unwrap();
    for (q, count) in [
        (json!({ "org_unit_id": of.division }), 1),
        (json!({ "org_unit_id": of.team }), 4),
        (
            json!({ "org_unit_id": of.division, "include_sub_units": true }),
            7,
        ),
        (
            json!({ "hired_from": "2024-01-02", "hired_to": "2024-01-04" }),
            3,
        ),
        (json!({ "hired_from": "2024-01-06" }), 2),
        (json!({ "hired_to": "2024-01-01" }), 1),
        (json!({ "hired_to": "2024-01-01", "as_of": today }), 1),
        (
            json!({ "org_unit_id": of.other, "include_sub_units": true, "as_of": today }),
            2,
        ),
    ] {
        assert_eq!(listed(&t, &me, &q).await, count, "{q}");
        assert_eq!(facets(&t, &me, &q).await.total, count, "{q}");
    }
    let refused =
        t.hr.list_employees(me, query(json!({ "hired_from": "2024.1.2" })))
            .await;
    assert_eq!(refused.unwrap_err().status.as_u16(), 422);
}

/// 200 teams in twenty divisions. The API SLO is the time limit of the tree and of the list.
async fn tree_within_the_api_budget(pool: PgPool, people: usize) {
    let t = tenant(&pool).await;
    let actor = user(&pool, t.org, None).await;
    let w = world_count(&pool, t.org, actor, people).await;
    let site = Uuid::new_v4();
    let mut sql = plant(&w, site);
    let divisions: [Uuid; 20] = std::array::from_fn(|_| Uuid::new_v4());
    for (n, division) in divisions.into_iter().enumerate() {
        sql.push_str(&unit(
            &w,
            division,
            &format!("Division {n}"),
            "department",
            Some(site),
        ));
        for m in 0..10 {
            let (team, slot) = (Uuid::new_v4(), n * 10 + m);
            sql.push_str(&unit(
                &w,
                team,
                &format!("Team {slot}"),
                "department",
                Some(division),
            ));
            sql.push_str(&format!(
                "UPDATE employees SET org_unit_id = '{team}' WHERE org_id = '{}' \
                   AND substr(employee_number, 3)::int % 200 = {slot};",
                w.org
            ));
        }
    }
    sql.push_str(&format!(
        "UPDATE employees SET hire_on = DATE '2023-07-01' + substr(employee_number, 3)::int % 700 \
           WHERE org_id = '{0}'; \
         UPDATE employees SET hire_date = hire_on::text WHERE org_id = '{0}'; ANALYZE;",
        w.org
    ));
    seed(&pool, sql).await;
    let me = reader(&w);
    let seconds: f64 = include_str!("../../../../../app/slos/api-latency.openslo.yaml")
        .lines()
        .find_map(|line| line.trim().strip_prefix("value: "))
        .unwrap()
        .parse()
        .unwrap();
    let current = "ACTIVE,ON_LEAVE,PRE_HIRE,UNKNOWN";
    let whole = json!({ "status": current });
    let tree = json!({ "status": current, "with_departments": true });
    let division =
        json!({ "status": current, "org_unit_id": divisions[0], "include_sub_units": true });
    let hired = json!({ "status": current, "hired_from": "2024-01-01", "hired_to": "2024-12-31" });
    for (name, q) in [
        ("tree", &tree),
        ("list", &whole),
        ("division", &division),
        ("hired", &hired),
    ] {
        let mut samples = Vec::new();
        for _ in 0..24 {
            let started = Instant::now();
            if name == "tree" {
                assert_eq!(facets(&t, &me, q).await.departments.unwrap().len(), 220);
            } else {
                listed(&t, &me, q).await;
            }
            samples.push(started.elapsed());
        }
        let mut samples = samples.split_off(4);
        samples.sort_unstable();
        let (p50, p95) = (samples[9], samples[18]);
        eprintln!("{people} people, {name}: p50={p50:?} p95={p95:?}");
        assert!(
            p95 <= Duration::from_secs_f64(seconds),
            "{name} at {people}: {p95:?}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_tree_and_the_list_at_two_thousand_people(pool: PgPool) {
    tree_within_the_api_budget(pool, 2_000).await;
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_tree_and_the_list_at_ten_thousand_people(pool: PgPool) {
    tree_within_the_api_budget(pool, 10_000).await;
}

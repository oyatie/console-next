// SPDX-License-Identifier: LicenseRef-Proprietary
#![allow(clippy::unwrap_used)]
use super::{ALL, PAGE};
use crate::PgOrgStore;
use console_identity_application::MyAccessLogQuery;
use console_kernel_core::{BranchScope, OrgId, UserId};
use console_platform_authz::Principal;
use console_platform_test_support::{
    runtime_role_pool, seed_active_user, seed_org_and_super_admin,
};
use sqlx::PgPool;
use uuid::Uuid;

struct World {
    owner: PgPool,
    one: PgPool,
    org: OrgId,
    /// Named in every fortieth event; in all fifty that share the time of the 5,000th; only in the last hundred; never.
    people: [UserId; 4],
}

/// 7,000 events, fifty at a time with the same time, read over one connection so that its reads can be counted.
/// Each also names the second one's account id as an employee's id, which makes none of them an event about that account.
async fn world(owner: PgPool) -> World {
    let org = OrgId::new();
    let often = seed_org_and_super_admin(&owner, *org.as_uuid(), "own-log").await;
    let mut people = [often; 4];
    for person in &mut people[1..] {
        *person = seed_active_user(&owner, *org.as_uuid(), "MEMBER", "named").await;
    }
    let [_, edge, old, _] = people;
    sqlx::query("INSERT INTO audit_events(org_id,actor,action,target_type,target_id,trace_id,span_id,occurred_at,created_at,after_snap) SELECT $1,$2,'employee.read','employee','test',repeat('a',32),repeat('b',16),at,at,jsonb_build_object('self_read',false,'subject_ids',jsonb_build_array($3),'user_subject_ids',to_jsonb(array_remove(ARRAY[CASE WHEN n%40=0 THEN $2 END,CASE WHEN n BETWEEN 4975 AND 5024 THEN $3 END,CASE WHEN n>6900 THEN $4 END],NULL))) FROM generate_series(1,7000) n CROSS JOIN LATERAL (SELECT '2026-09-01T00:00:00Z'::timestamptz-(n+25)/50*interval '1 second' AS at) t")
        .bind(org.as_uuid()).bind(often.as_uuid()).bind(edge.as_uuid()).bind(old.as_uuid())
        .execute(&owner).await.unwrap();
    sqlx::raw_sql("ANALYZE audit_events")
        .execute(&owner)
        .await
        .unwrap();
    let one = runtime_role_pool(&owner).await.options().clone();
    let one = one
        .max_connections(1)
        .connect_with(owner.connect_options().as_ref().clone())
        .await
        .unwrap();
    World {
        owner,
        one,
        org,
        people,
    }
}

impl World {
    async fn page(
        &self,
        person: UserId,
        limit: i64,
        cursor: Option<String>,
    ) -> (Vec<Uuid>, Option<String>) {
        let principal = Principal::new(person, self.org, Default::default(), BranchScope::All);
        let limit = Some(limit);
        let page = PgOrgStore::new(self.one.clone())
            .list_my_access_log(&principal, MyAccessLogQuery { limit, cursor })
            .await
            .unwrap();
        let ids = page.items.iter().map(|item| item.event_id).collect();
        (ids, page.next_cursor)
    }

    /// How often everything about a person was collected.
    async fn collected(&self) -> i64 {
        sqlx::query("SELECT pg_stat_force_next_flush()")
            .execute(&self.one)
            .await
            .unwrap();
        sqlx::query_scalar("SELECT idx_scan FROM pg_stat_user_indexes WHERE indexrelname='idx_audit_events_user_subject_ids_gin'")
            .fetch_one(&self.one).await.unwrap()
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn pages_from_the_newest_events_are_the_pages_of_the_whole_log(pool: PgPool) {
    let w = world(pool).await;
    for (person, named) in w.people.into_iter().zip([175, 50, 100, 0]) {
        let whole: Vec<Uuid> = sqlx::query_scalar("SELECT id FROM audit_events WHERE org_id=$1 AND after_snap->'user_subject_ids' ? $2::text ORDER BY created_at DESC,id DESC")
            .bind(w.org.as_uuid()).bind(person.as_uuid()).fetch_all(&w.owner).await.unwrap();
        assert_eq!(whole.len(), named);
        for limit in [3, 20, 100] {
            let (mut read, mut cursor) = w.page(person, limit, None).await;
            while cursor.is_some() {
                let (page, next) = w.page(person, limit, cursor).await;
                read.extend(page);
                cursor = next;
            }
            assert_eq!(read, whole, "{named} events, {limit} on a page");
        }
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_page_among_the_newest_events_does_not_collect_the_whole_log(pool: PgPool) {
    let w = world(pool).await;
    let [often, edge, old, never] = w.people;
    let before = w.collected().await;
    // The second one's first page ends among the events that share the time of the 5,000th.
    for (person, limit) in [(often, 100), (edge, 3)] {
        w.page(person, limit, None).await;
        assert_eq!(w.collected().await, before);
    }
    for person in [old, never] {
        let before = w.collected().await;
        w.page(person, 20, None).await;
        assert!(w.collected().await > before, "see when all is collected");
    }
}

fn loops(node: &serde_json::Value, table: &str) -> Vec<f64> {
    let mut found = Vec::new();
    if node["Relation Name"] == table {
        found.push(node["Actual Loops"].as_f64().unwrap());
    }
    for child in node["Plans"].as_array().into_iter().flatten() {
        found.extend(loops(child, table));
    }
    found
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn names_are_looked_up_for_the_rows_of_the_page_only(pool: PgPool) {
    let w = world(pool).await;
    let mut tx = w.one.begin().await.unwrap();
    sqlx::query("SELECT set_config('app.current_org',$1,true)")
        .bind(w.org.as_uuid().to_string())
        .execute(tx.as_mut())
        .await
        .unwrap();
    let plan: serde_json::Value = sqlx::QueryBuilder::new("EXPLAIN (ANALYZE, FORMAT JSON) ")
        .push(PAGE.replace("{events}", ALL))
        .build_query_scalar()
        .bind(w.org.as_uuid())
        .bind(w.people[0].as_uuid())
        .bind(None::<Uuid>)
        .bind(None::<time::OffsetDateTime>)
        .bind(None::<Uuid>)
        .bind(21_i64)
        .fetch_one(tx.as_mut())
        .await
        .unwrap();
    let names = loops(&plan[0]["Plan"], "users");
    assert!(!names.is_empty(), "{plan:#}");
    assert!(names.iter().all(|n| *n <= 21.0), "{names:?}");
}

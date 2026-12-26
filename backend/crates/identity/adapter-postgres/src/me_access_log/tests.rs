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
    reader: UserId,
}

/// One connection, so that what it reads can be counted.
async fn world(owner: PgPool) -> World {
    let org = OrgId::new();
    let reader = seed_org_and_super_admin(&owner, *org.as_uuid(), "own-log").await;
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
        reader,
    }
}

impl World {
    /// `count` reads of these people's records, one a second, the last one `ago` seconds ago.
    async fn reads(&self, people: &[Uuid], count: i64, ago: i64) {
        sqlx::query("INSERT INTO audit_events(org_id,actor,action,target_type,target_id,trace_id,span_id,occurred_at,created_at,after_snap) SELECT $1,$2,'employee.read','employee','test',repeat('a',32),repeat('b',16),now(),now()-(n+$5)*interval '1 second',jsonb_build_object('self_read',false,'user_subject_ids',$3::jsonb) FROM generate_series(1,$4) n")
            .bind(self.org.as_uuid()).bind(self.reader.as_uuid()).bind(serde_json::json!(people)).bind(count).bind(ago)
            .execute(&self.owner).await.unwrap();
    }

    async fn log(&self, person: UserId) -> Vec<usize> {
        let store = PgOrgStore::new(self.one.clone());
        let principal = Principal::new(person, self.org, Default::default(), BranchScope::All);
        let (mut pages, mut seen, mut cursor) = (Vec::new(), Vec::new(), None);
        loop {
            let query = MyAccessLogQuery {
                limit: None,
                cursor,
            };
            let page = store.list_my_access_log(&principal, query).await.unwrap();
            pages.push(page.items.len());
            seen.extend(page.items.iter().map(|item| item.event_id));
            cursor = page.next_cursor;
            if cursor.is_none() {
                break;
            }
        }
        let all = seen.len();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), all, "each event once");
        pages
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
async fn a_page_among_the_newest_events_does_not_collect_the_whole_log(pool: PgPool) {
    let w = world(pool).await;
    let org = *w.org.as_uuid();
    let often = seed_active_user(&w.owner, org, "MEMBER", "often").await;
    let rarely = seed_active_user(&w.owner, org, "MEMBER", "rarely").await;
    let never = seed_active_user(&w.owner, org, "MEMBER", "never").await;
    // Newest first: 45 about one person, then more about nobody than one look at the newest covers, then old ones.
    w.reads(&[*often.as_uuid()], 45, 0).await;
    w.reads(&[], 10_000, 100).await;
    w.reads(&[*often.as_uuid(), *rarely.as_uuid()], 23, 20_000)
        .await;
    sqlx::raw_sql("ANALYZE audit_events")
        .execute(&w.owner)
        .await
        .unwrap();
    let before = w.collected().await;
    let first = MyAccessLogQuery {
        limit: Some(40),
        cursor: None,
    };
    let principal = Principal::new(often, w.org, Default::default(), BranchScope::All);
    let page = PgOrgStore::new(w.one.clone())
        .list_my_access_log(&principal, first)
        .await
        .unwrap();
    assert_eq!(page.items.len(), 40);
    assert_eq!(w.collected().await, before);
    assert_eq!(w.log(often).await, [20, 20, 20, 8]);
    assert_eq!(w.log(rarely).await, [20, 3]);
    assert!(w.collected().await > before, "see when all is collected");
    assert_eq!(w.log(never).await, [0]);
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
    w.reads(&[*w.reader.as_uuid()], 300, 0).await;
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
        .bind(w.reader.as_uuid())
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

// SPDX-License-Identifier: LicenseRef-Proprietary
//! The filing ranking and hydration statements of a measured first page, EXPLAINed with their own binds.
use super::age_scale;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

pub(super) async fn explain_filings(pool: &PgPool, org: Uuid, page: &Value, events: &[Value]) {
    let statement = |part: &str| {
        events
            .iter()
            .filter_map(|e| e["fields"]["db.statement"].as_str())
            .find(|s| s.contains(part))
            .unwrap()
    };
    let ids: Vec<String> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|item| {
            item["id"]
                .as_str()
                .filter(|id| id.starts_with("insurance_filing_"))
                .map(str::to_owned)
        })
        .collect();
    assert!(
        !ids.is_empty(),
        "current hires must exercise filing hydration"
    );
    // The read binds the selected tasks' event ids, then the task keys.
    let selected: Vec<Uuid> = ids
        .iter()
        .map(|id| id.split(':').nth(1).unwrap().parse().unwrap())
        .collect();
    let wanted = selected.len() as u64;
    let bounds = age_scale::filing_periods(pool, org).await;
    let as_of = time::OffsetDateTime::parse(
        page["as_of"].as_str().unwrap(),
        &time::format_description::well_known::Rfc3339,
    )
    .unwrap();
    let runtime = console_platform_test_support::runtime_role_pool(pool).await;
    // Every filing of the tenant is ranked first; this is the longest statement of the page.
    let ranking = plan(
        &runtime,
        org,
        statement("array_agg(inbox_id)"),
        (&bounds, as_of),
        None,
    )
    .await;
    eprintln!(
        "ranking EXPLAIN: planning_ms={}, execution_ms={}",
        ranking[0]["Planning Time"], ranking[0]["Execution Time"]
    );
    let plan = plan(
        &runtime,
        org,
        statement("WHERE inbox_id = ANY("),
        (&bounds, as_of),
        Some((selected, ids)),
    )
    .await;
    fn probes(node: &Value) -> u64 {
        let own = if node["Relation Name"] == "person_revisions" {
            node["Actual Loops"].as_u64().unwrap()
        } else {
            0
        };
        node["Plans"].as_array().map_or(own, |children| {
            own.max(children.iter().map(probes).max().unwrap_or(0))
        })
    }
    // One pass over lifecycle events; a per-row probe runs once per loop and is not counted.
    fn widest_event_scan(node: &Value) -> u64 {
        let own =
            if node["Relation Name"] == "employee_lifecycle_events" && node["Actual Loops"] == 1 {
                node["Actual Rows"].as_f64().unwrap() as u64
            } else {
                0
            };
        node["Plans"].as_array().map_or(own, |children| {
            own.max(children.iter().map(widest_event_scan).max().unwrap_or(0))
        })
    }
    let probes = probes(&plan[0]["Plan"]);
    let events = widest_event_scan(&plan[0]["Plan"]);
    eprintln!(
        "filing EXPLAIN: person revision probes={probes}, widest event scan={events}, execution_ms={}",
        plan[0]["Execution Time"]
    );
    assert!(
        probes > 0 && probes <= 52,
        "filing hydration scanned beyond its selected batch: {plan}"
    );
    // Only the selected events resolve their filing date (and its corrected hire date), not the tenant's.
    assert!(
        events <= wanted,
        "filing hydration read {events} lifecycle events for {wanted} selected tasks: {plan}"
    );
}

/// Both statements bind the tenant, its rule periods and the page's moment first, and that moment last again.
async fn plan(
    runtime: &PgPool,
    org: Uuid,
    sql: &str,
    (bounds, as_of): (&Value, time::OffsetDateTime),
    selected: Option<(Vec<Uuid>, Vec<String>)>,
) -> Value {
    let (sql, bounds) = (
        format!("EXPLAIN (ANALYZE, BUFFERS, FORMAT JSON) {sql}"),
        bounds.clone(),
    );
    console_platform_db::with_org_conn::<_, _, console_platform_db::DbError>(
        runtime,
        console_kernel_core::OrgId::from_uuid(org),
        move |tx| {
            Box::pin(async move {
                sqlx::query("SET LOCAL jit=off")
                    .execute(tx.as_mut())
                    .await?;
                let mut query = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                    .bind(org)
                    .bind(bounds)
                    .bind(as_of);
                if let Some((events, tasks)) = selected {
                    query = query.bind(events).bind(tasks);
                }
                Ok(query.bind(as_of).fetch_one(tx.as_mut()).await?)
            })
        },
    )
    .await
    .unwrap()
}

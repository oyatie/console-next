// SPDX-License-Identifier: LicenseRef-Proprietary
use super::{
    event,
    support::principal,
    world::{inbox_position, list, plant, register_rules, world},
};
use console_hr_adapter_postgres::statutory::{FilingQuery, FilingTask};
use sqlx::PgPool;

/// The queue ranks a hire's reports together until one of them has something of its own; the list reads each alone.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_queue_names_the_open_filings_of_the_list_in_order_whatever_is_recorded(pool: PgPool) {
    let w = world(&pool).await;
    let p = principal(w.tenant.org, w.user);
    let mut hires = Vec::new();
    for on in ["2026-09-01", "2026-09-01", "2026-09-01", "2026-09-04"] {
        hires.push(event(&pool, &w, "ONBOARD", on, None).await);
    }
    event(&pool, &w, "RETURN_FROM_LEAVE", "2026-09-03", None).await;
    let (reported, assessed, asked) = (hires[0], hires[1], hires[2]);
    for (sql, event) in [
        "INSERT INTO insurance_filing_records(org_id,event_id,filing_kind,insurer,version,action,completed_on,actor,idempotency_key,request_hash) \
         SELECT $1,$2,'ACQUIRE','NPS',1,'COMPLETE','2026-09-02',created_by,'reported',repeat('0',64) FROM employee_lifecycle_events WHERE org_id=$1 AND id=$2",
        "INSERT INTO insurance_filing_records(org_id,event_id,filing_kind,insurer,version,action,applicability_facts,actor,idempotency_key,request_hash) \
         SELECT $1,$2,'ACQUIRE','EI',1,'ASSESS','{\"weekly_hours\":10,\"monthly_hours\":40}',created_by,'assessed',repeat('0',64) FROM employee_lifecycle_events WHERE org_id=$1 AND id=$2",
        "INSERT INTO insurance_filing_requests(org_id,employee_id,source_event_id,filing_kind,anchor_on,actor,idempotency_key,request_hash) \
         SELECT $1,employee_id,$2,'ACQUIRE_REQUESTED','2026-09-02',created_by,'asked',repeat('0',64) FROM employee_lifecycle_events WHERE org_id=$1 AND id=$2",
    ]
    .into_iter()
    .zip([reported, assessed, asked])
    {
        plant(&pool, &w, sql, event, &[]).await;
    }
    let pending = FilingQuery {
        state: Some("PENDING".into()),
        ..list()
    };
    let mut open = w
        .tenant
        .hr
        .insurance_filings(p.clone(), pending, register_rules(&pool).await)
        .await
        .unwrap()
        .items;
    for event in hires {
        assert!(open.iter().any(|task| task.event_id == event));
    }
    // Without a due date it comes last.
    open.sort_by_key(|task| (task.due_date.is_none(), inbox_position(task)));
    let mut queue = Vec::new();
    let mut after = None;
    loop {
        let query = FilingQuery {
            limit: Some(5),
            ..list()
        };
        let (page, _) = w
            .tenant
            .hr
            .insurance_inbox_page(p.clone(), query, register_rules(&pool).await, after)
            .await
            .unwrap();
        assert_eq!(page.total, i64::try_from(open.len()).unwrap());
        after = page.items.last().map(inbox_position);
        queue.extend(page.items);
        if page.next.is_none() {
            break;
        }
    }
    let shown = |tasks: &[FilingTask]| serde_json::to_value(tasks).unwrap();
    assert_eq!(shown(&queue), shown(&open));
}

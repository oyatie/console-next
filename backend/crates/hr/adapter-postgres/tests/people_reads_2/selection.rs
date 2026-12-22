// SPDX-License-Identifier: LicenseRef-Proprietary
//! A personnel order for "everyone the filter matches" names the people the caller reviewed: the count they
//! confirmed and the roster stamp of that list. A stale count, a same-count swap or a missing stamp records nothing.

use console_kernel_core::UserId;
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

use crate::fixtures::{bulk_body, fixture, site};
use crate::lifecycle_grant;
use crate::support::{Tenant, employee, principal, query, tenant, user};

/// The stamp the roster hands the bulk bar for the active people `hr_user` sees.
async fn stamp(t: &Tenant, hr_user: UserId) -> Value {
    let page =
        t.hr.list_employees(
            principal(t.org, hr_user),
            query(json!({ "status": "ACTIVE", "with_roster_stamp": true, "limit": 1 })),
        )
        .await
        .unwrap();
    json!(page.roster_stamp.unwrap())
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn bulk_selection_by_query_minus_exclusions_checks_the_people_confirmed(pool: PgPool) {
    let t = tenant(&pool).await;
    let hr_user = user(&pool, t.org, None).await;
    lifecycle_grant::grant(&pool, t.org, *hr_user.as_uuid()).await;
    let team = site(&pool, t.org, *hr_user.as_uuid(), "Team").await;
    let mut active = Vec::new();
    for n in 0..4 {
        active.push(employee(&pool, t.org, &format!("A{n}"), &format!("A-{n}"), "ACTIVE").await);
    }
    let away = employee(&pool, t.org, "Away", "L-1", "ON_LEAVE").await;
    let reviewed = stamp(&t, hr_user).await;
    let selection = |expected: usize, stamp: &Value| {
        bulk_body(json!({ "to_org_unit_id": team, "selection": {
            "query": { "status": "ACTIVE" },
            "exclude_employee_ids": [active[0]],
            "expected_count": expected,
            "expected_roster_stamp": stamp,
        } }))
    };
    let recorded = || async {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM employee_lifecycle_events WHERE org_id = $1",
        )
        .bind(t.org)
        .fetch_one(&pool)
        .await
        .unwrap()
    };
    let refused = |body, key: &'static str| {
        let hr = t.hr.clone();
        async move {
            let err = hr
                .bulk_lifecycle_events(principal(t.org, hr_user), key.into(), body)
                .await
                .unwrap_err();
            (err.status.as_u16(), err.code)
        }
    };
    let changed = (409, "bulk_selection_changed");

    assert_eq!(
        refused(selection(4, &reviewed), "bulk-select-stale-01").await,
        changed
    );
    assert_eq!(
        refused(selection(3, &Value::Null), "bulk-select-unstamped").await,
        changed
    );
    // One active person goes on leave and the person on leave comes back: three still match, not the three reviewed.
    let swap = "UPDATE employees SET employment_status = CASE WHEN id = $2 THEN 'ON_LEAVE' ELSE 'ACTIVE' END \
                WHERE org_id = $1 AND id IN ($2, $3)";
    fixture(&pool, swap, t.org, &[active[1], away]).await;
    assert_eq!(
        refused(selection(3, &reviewed), "bulk-select-swapped").await,
        changed
    );
    // Sent as a job, the same swap is refused at once and leaves no job behind.
    let job = json!({
        "event_type": "TRANSFER", "effective_date": time::OffsetDateTime::now_utc().date().to_string(),
        "comment": "bulk", "signoffs": { "privacy_notice_ack": true, "korean_labor_law_ack": true },
        "to_org_unit_id": team,
        "selection": { "query": { "status": "ACTIVE" }, "exclude_employee_ids": [active[0]],
            "expected_count": 3, "expected_roster_stamp": reviewed },
    });
    let err = t
        .hr
        .accept_bulk_lifecycle_job(&principal(t.org, hr_user), "bulk-select-job-01".into(), job)
        .await
        .unwrap_err();
    assert_eq!((err.status.as_u16(), err.code), changed);
    let jobs: i64 =
        sqlx::query_scalar("SELECT count(*) FROM employee_lifecycle_bulk_jobs WHERE org_id = $1")
            .bind(t.org)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((jobs, recorded().await), (0, 0));
    fixture(&pool, swap, t.org, &[away, active[1]]).await;

    let done =
        t.hr.bulk_lifecycle_events(
            principal(t.org, hr_user),
            "bulk-select-ok-0001".into(),
            selection(3, &reviewed),
        )
        .await
        .unwrap();
    let moved: Vec<Uuid> = done["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| serde_json::from_value(i["employee_id"].clone()).unwrap())
        .collect();
    assert_eq!(moved.len(), 3);
    assert!(!moved.contains(&active[0]));
    let audit: Value = sqlx::query_scalar(
        "SELECT after_snap FROM audit_events WHERE org_id = $1 AND action = 'employee.lifecycle.bulk'",
    )
    .bind(t.org)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(audit["count"], 3);
    assert_eq!(audit["selection"]["expected_count"], 3);

    let both = bulk_body(json!({ "to_org_unit_id": team, "employee_ids": [active[1]],
        "selection": { "query": {}, "expected_count": 1 } }));
    assert_eq!(refused(both, "bulk-select-both-01").await.0, 422);
}

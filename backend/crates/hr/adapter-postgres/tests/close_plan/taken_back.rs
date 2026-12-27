// SPDX-License-Identifier: LicenseRef-Proprietary
//! The transfers of a closing are written for many people at once: what it does not name stays on each
//! record, and taking them back while the workplace is still open returns everyone as they were.

use serde_json::json;
use sqlx::PgPool;
use uuid::Uuid;

use crate::close_support::ORG;
use crate::fixture::*;
use crate::{common, lifecycle_grant};

type Record = (Option<Uuid>, Option<String>, Option<String>);

async fn records(owner: &PgPool, people: [Uuid; 3]) -> Vec<Record> {
    sqlx::query_as(
        "SELECT org_unit_id, worksite_name, worksite_address FROM employees \
         WHERE id = ANY($1) ORDER BY array_position($1, id)",
    )
    .bind(people.to_vec())
    .fetch_all(owner)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_recorded_place_of_work_outlasts_a_closing_and_its_way_back(owner: PgPool) {
    let s = Site::new(&owner).await;
    let people = [s.kim, s.lee, s.park];
    sqlx::query("UPDATE employees SET worksite_name = 'Plant 1', worksite_address = '9 Hill Road' WHERE id = $1")
        .bind(s.lee)
        .execute(&owner)
        .await
        .unwrap();
    let before = records(&owner, people).await;
    let to = |person| json!({ "employee_id": person, "action": "TRANSFER", "to_org_unit_id": s.hr_team });
    let plan = json!({
        "closed_on": today().to_string(),
        "units": [
            { "org_unit_id": s.dev, "action": "DISSOLVE" },
            { "org_unit_id": s.logistics, "action": "DISSOLVE" },
        ],
        "people": [to(s.kim), to(s.lee), to(s.park), { "employee_id": s.choi, "action": "EXIT" }],
    });
    // The exit keeps the workplace open: it could take nobody back once it is closed.
    let job = s.plan(plan).await.unwrap();
    assert_eq!(job.state, "WAITING");
    for person in people {
        assert_eq!(common::placed_at(&owner, person).await, s.w.hq);
    }
    let place = Some("Plant 1".to_owned());
    let address = Some("9 Hill Road".to_owned());
    assert_eq!(
        records(&owner, people).await,
        [
            (Some(s.hr_team), None, None),
            (Some(s.hr_team), place, address),
            (Some(s.hr_team), None, None)
        ]
    );
    let named: i64 = scalar(&owner, "SELECT count(*) FROM employee_lifecycle_events WHERE batch_id = $1 AND (from_worksite_name IS NOT NULL OR to_worksite_name IS NOT NULL)", job.id).await;
    assert_eq!(named, 0, "a closing names no recorded place of work");

    lifecycle_grant::grant(&owner, ORG, *s.w.actor.user.as_uuid()).await;
    let back = json!({"reason_code": "INPUT_ERROR", "confirm_cascades": true});
    let who = s.planner(Uuid::new_v4()).principal;
    let done =
        s.hr.rescind_lifecycle_batch(who, job.id, serde_json::from_value(back).unwrap())
            .await
            .unwrap();
    assert_eq!(done.len(), 3);
    for person in people {
        assert_eq!(common::placed_at(&owner, person).await, s.w.branch);
    }
    assert_eq!(records(&owner, people).await, before);
}

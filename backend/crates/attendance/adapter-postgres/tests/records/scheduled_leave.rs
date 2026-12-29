// SPDX-License-Identifier: LicenseRef-Proprietary
//! A leave of absence or a return that is still ahead (SCHEDULED) already decides which of its days owe a schedule.

use console_attendance_adapter_postgres::GridQuery;
use console_attendance_domain::records::Mark;
use sqlx::PgPool;
use time::{Date, Duration};
use uuid::Uuid;

use super::support::{TestReads, World, future, seed, world};
use super::unscheduled::planned_once;

/// The days of `first`'s month on which `who` is short of a schedule, as the month grid marks them.
async fn short_of_a_schedule(w: &World, first: Date, who: Uuid) -> Vec<Date> {
    let grid = w
        .store
        .month_grid(
            &w.hr(),
            GridQuery {
                month: first.to_string()[..7].to_owned(),
                limit: 100,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    grid.rows
        .iter()
        .filter(|r| r.employee_id == who)
        .flat_map(|r| &r.cells)
        .filter(|c| c.marks.contains(&Mark::NoSchedule))
        .map(|c| c.date)
        .collect()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leave_of_absence_or_a_return_still_ahead_decides_which_days_owe_a_schedule(
    owner: PgPool,
) {
    let w = world(owner).await;
    planned_once(&w).await;
    // Nobody has a schedule any more. The first person has been on a leave of absence since September and returns on the
    // 11th of a month still ahead; the second starts one on the 6th.
    let first = future();
    let (away, back) = (first + Duration::days(5), first + Duration::days(10));
    let (org, admin, kim, lee, returning) =
        (w.org, w.admin, w.people[0], w.people[1], Uuid::new_v4());
    seed(
        &w.owner,
        format!(
            "INSERT INTO employee_lifecycle_events (id,org_id,employee_id,event_type,from_status,to_status,effective_date,leave_type,comment,created_by,state) VALUES \
             (gen_random_uuid(),'{org}','{kim}','LEAVE_OF_ABSENCE','ACTIVE','ON_LEAVE','2026-09-01','PERSONAL','leave','{admin}','APPLIED'), \
             ('{returning}','{org}','{kim}','RETURN_FROM_LEAVE','ON_LEAVE','ACTIVE','{back}',NULL,'return','{admin}','SCHEDULED'), \
             (gen_random_uuid(),'{org}','{lee}','LEAVE_OF_ABSENCE','ACTIVE','ON_LEAVE','{away}','PERSONAL','leave','{admin}','SCHEDULED');"
        ),
    )
    .await;
    let month: Vec<Date> = (0..31)
        .map(|d| first + Duration::days(d))
        .take_while(|d| d.month() == first.month())
        .collect();
    assert_eq!(
        short_of_a_schedule(&w, first, kim).await,
        month
            .iter()
            .copied()
            .filter(|d| *d >= back)
            .collect::<Vec<_>>(),
        "from the planned return a schedule is owed again"
    );
    assert_eq!(
        short_of_a_schedule(&w, first, lee).await,
        month
            .iter()
            .copied()
            .filter(|d| *d < away)
            .collect::<Vec<_>>(),
        "from the planned start no schedule is owed"
    );
    seed(
        &w.owner,
        format!(
            "UPDATE employee_lifecycle_events SET state = 'CANCELLED', cancelled_by = '{admin}', cancelled_at = now(), \
             cancel_reason = 'withdrawn' WHERE id = '{returning}';"
        ),
    )
    .await;
    assert_eq!(
        short_of_a_schedule(&w, first, kim).await,
        Vec::<Date>::new(),
        "a cancelled return leaves the leave of absence open"
    );
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person on a leave of absence with nothing recorded owes no schedule, so the tree and the preview leave them out
//! of the unscheduled count, from the day the leave starts until the day they return.

use super::support::{TestReads, assign, future, key, office, seed, world};
use console_attendance_adapter_postgres::BoardQuery;
use console_attendance_application::records::{
    CellInput, EntrySource, Evidence, EvidenceKind, SaveInput,
};
use console_attendance_domain::schedule::Level;
use sqlx::PgPool;
use time::Duration;
use time::macros::date;
use uuid::Uuid;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_on_a_leave_of_absence_with_nothing_recorded_owes_no_schedule_in_the_tree_or_the_preview(
    owner: PgPool,
) {
    let w = world(owner).await;
    let (org, admin, seoul) = (w.org, w.admin, w.people[2]);
    let from = date!(2026 - 01 - 01);
    // Nobody has a schedule; the person at Seoul is on a leave of absence from the start of the year.
    seed(
        &w.owner,
        format!(
            "INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,from_status,to_status,effective_date,leave_type,comment,created_by,state) \
             VALUES ('{org}','{seoul}','LEAVE_OF_ABSENCE','ACTIVE','ON_LEAVE','{from}','PERSONAL','leave','{admin}','APPLIED');"
        ),
    )
    .await;
    let tree = w.store.schedule_tree(&w.hr(), None).await.unwrap();
    assert_eq!((tree.people_total, tree.people_unscheduled), (3, 2));
    let board = w
        .store
        .day_board(
            &w.hr(),
            BoardQuery {
                date: Some(tree.date),
                no_schedule_only: true,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        board.groups.iter().map(|g| g.rows.len()).sum::<usize>(),
        2,
        "the tree's count opens exactly the board's rows"
    );
    let (p, _) = w
        .store
        .create_pattern(&w.hr(), &key(), office("Office"))
        .await
        .unwrap();
    let preview = w
        .store
        .preview_schedule(
            &w.hr(),
            assign(Level::Workplace, w.workplaces[0], p.id, from),
        )
        .await
        .unwrap();
    assert_eq!((preview.people_changed, preview.unscheduled_after), (2, 0));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_on_a_leave_of_absence_who_recorded_time_owes_a_schedule_in_the_tree_and_the_preview(
    owner: PgPool,
) {
    let w = world(owner).await;
    let (org, admin, seoul) = (w.org, w.admin, w.people[2]);
    let worked = date!(2026 - 03 - 03);
    // Nobody has a schedule; the person at Seoul is on a leave of absence from the start of the year and records time
    // on one of its days, which still needs a schedule to judge it.
    seed(
        &w.owner,
        format!(
            "INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,from_status,to_status,effective_date,leave_type,comment,created_by,state) \
             VALUES ('{org}','{seoul}','LEAVE_OF_ABSENCE','ACTIVE','ON_LEAVE','2026-01-01','PERSONAL','leave','{admin}','APPLIED');"
        ),
    )
    .await;
    let time = SaveInput {
        cells: vec![CellInput {
            employee_id: seoul,
            work_date: worked,
            value: "9-18".into(),
            long_span_confirmed: false,
            base_entry_id: None,
            hours: None,
            approves_minutes: 0,
            clocked_at: None,
        }],
        source: EntrySource::Manual,
        evidence: Evidence {
            kind: EvidenceKind::PaperSheet,
            note: None,
            confirmer_employee_id: None,
        },
    };
    w.store.save_entries(&w.hr(), &key(), time).await.unwrap();
    let tree = w.store.schedule_tree(&w.hr(), Some(worked)).await.unwrap();
    assert_eq!((tree.people_total, tree.people_unscheduled), (3, 3));
    let (p, _) = w
        .store
        .create_pattern(&w.hr(), &key(), office("Office"))
        .await
        .unwrap();
    let preview = w
        .store
        .preview_schedule(
            &w.hr(),
            assign(Level::Workplace, w.workplaces[0], p.id, worked),
        )
        .await
        .unwrap();
    assert_eq!((preview.people_changed, preview.unscheduled_after), (2, 1));
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_leave_of_absence_or_a_return_still_ahead_moves_the_trees_unscheduled_count_on_its_day(
    owner: PgPool,
) {
    let w = world(owner).await;
    // Nobody has a schedule. The person at Seoul has been on a leave of absence since January and returns on a day
    // still ahead; the second person starts one before that.
    let first = future();
    let (away, back) = (first + Duration::days(5), first + Duration::days(10));
    let (org, admin, lee, seoul, returning) =
        (w.org, w.admin, w.people[1], w.people[2], Uuid::new_v4());
    seed(
        &w.owner,
        format!(
            "INSERT INTO employee_lifecycle_events (id,org_id,employee_id,event_type,from_status,to_status,effective_date,leave_type,comment,created_by,state) VALUES \
             (gen_random_uuid(),'{org}','{seoul}','LEAVE_OF_ABSENCE','ACTIVE','ON_LEAVE','2026-01-01','PERSONAL','leave','{admin}','APPLIED'), \
             ('{returning}','{org}','{seoul}','RETURN_FROM_LEAVE','ON_LEAVE','ACTIVE','{back}',NULL,'return','{admin}','SCHEDULED'), \
             (gen_random_uuid(),'{org}','{lee}','LEAVE_OF_ABSENCE','ACTIVE','ON_LEAVE','{away}','PERSONAL','leave','{admin}','SCHEDULED');"
        ),
    )
    .await;
    let unscheduled = async |day| {
        w.store
            .schedule_tree(&w.hr(), Some(day))
            .await
            .unwrap()
            .people_unscheduled
    };
    assert_eq!(
        (
            unscheduled(first).await,
            unscheduled(away).await,
            unscheduled(back).await
        ),
        (2, 1, 2),
        "the planned start and the planned return each move the count on their day"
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
        unscheduled(back).await,
        1,
        "a cancelled return leaves the leave of absence open"
    );
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! A move between departments with different schedules: the days before it keep the schedule of
//! the department the person was in, in every schedule read, whenever the read is made.

use super::support::{World, assign, key, office, seed, today, world};

use console_attendance_adapter_postgres::ScheduleStoreError;
use console_attendance_adapter_postgres::schedule::employee_schedule_spans_in_tx;
use console_attendance_application::schedule::{PatternInput, ScheduleTree};
use console_attendance_domain::schedule::{DayKind, Level};
use console_kernel_core::OrgId;
use console_platform_db::with_org_conn;
use serde_json::json;
use sqlx::PgPool;
use time::{Date, Duration, macros::date};
use uuid::Uuid;

const MOVED_ON: Date = date!(2026 - 11 - 11);

/// The first person left the team for a new department on [`MOVED_ON`]; the second stayed. The
/// team works from 09:00, the new department from 07:00.
async fn moved(owner: PgPool) -> (World, Uuid) {
    let w = world(owner).await;
    let (org, admin, team, new) = (w.org, w.admin, w.team, Uuid::new_v4());
    let mover = w.people[0];
    seed(&w.owner, format!(
        "INSERT INTO org_units (org_id, id) VALUES ('{org}', '{new}'); \
         INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
         SELECT org_id, '{new}', 1, gen_random_uuid(), actor_id, payload_digest, attributes || '{{\"name\": \"Assembly\"}}', receipt \
         FROM org_unit_revisions WHERE org_unit_id = '{team}'; \
         UPDATE employees SET org_unit_id = '{new}' WHERE id = '{mover}'; \
         INSERT INTO employee_lifecycle_events \
           (org_id, employee_id, event_type, to_status, from_org_unit_id, to_org_unit_id, effective_date, comment, created_by) \
         VALUES ('{org}', '{mover}', 'ONBOARD', 'ACTIVE', NULL, '{team}', '2020-01-02', 'hire', '{admin}'), \
                ('{org}', '{mover}', 'TRANSFER', 'ACTIVE', '{team}', '{new}', '{MOVED_ON}', 'move', '{admin}')"
    )).await;
    let early = json!({"kind": "WORK", "shift": {"start": 420, "end": 960, "breaks": [{"start": 660, "end": 720}]}});
    let early = PatternInput {
        days: Some(
            json!([early, early, early, early, early, {"kind": "REST_DAY"}, {"kind": "WEEKLY_HOLIDAY"}]),
        ),
        ..office("Early")
    };
    for (unit, input) in [(team, office("Office")), (new, early)] {
        let (pattern, _) = w
            .store
            .create_pattern(&w.hr(), &key(), input)
            .await
            .unwrap();
        let from = date!(2026 - 01 - 01);
        let input = assign(Level::Department, unit, pattern.id, from);
        w.store
            .assign_schedule(&w.hr(), &key(), input)
            .await
            .unwrap();
    }
    (w, new)
}

/// The start of every working day of November for `person`.
async fn starts(w: &World, person: Uuid) -> Vec<(Date, u16)> {
    let read = w
        .store
        .schedule_calendar(&w.hr(), Level::Person, person, "2026-11".into())
        .await
        .unwrap();
    read.days
        .iter()
        .filter(|d| d.kind == DayKind::Work)
        .map(|d| (d.date, d.shift.as_ref().unwrap().start))
        .collect()
}

fn people(tree: &ScheduleTree, unit: Uuid) -> i64 {
    tree.nodes.iter().find(|n| n.id == unit).unwrap().people
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_person_follows_the_new_departments_schedule_from_the_day_they_move(owner: PgPool) {
    let (w, new) = moved(owner).await;
    let [mover, stayer, _] = w.people;
    let days = starts(&w, mover).await;
    assert_eq!(days.len(), 21);
    for (date, start) in days {
        let expected = if date < MOVED_ON { 540 } else { 420 };
        assert_eq!(start, expected, "{date}");
    }
    assert!(starts(&w, stayer).await.iter().all(|(_, s)| *s == 540));

    // Leave charged over the move reads the same days.
    let asked = (mover, MOVED_ON - Duration::days(1), MOVED_ON);
    let span =
        with_org_conn::<_, _, ScheduleStoreError>(w.store.pool(), OrgId::from_uuid(w.org), |tx| {
            Box::pin(async move { employee_schedule_spans_in_tx(tx, &[asked]).await })
        })
        .await
        .unwrap()
        .pop()
        .flatten()
        .unwrap();
    assert_ne!(span.days[0].layer_id, span.days[1].layer_id);

    // The tree counts the person where they were that day.
    for (date, counts) in [
        (MOVED_ON - Duration::days(1), (2, 0)),
        (MOVED_ON, (1, 1)),
        (today(), (1, 1)),
    ] {
        let tree = w.store.schedule_tree(&w.hr(), Some(date)).await.unwrap();
        assert_eq!(
            (people(&tree, w.team), people(&tree, new)),
            counts,
            "{date}"
        );
    }

    // A change of the old department's schedule reaches whoever is in it on its first day.
    let pattern = w.store.list_patterns(&w.hr(), false).await.unwrap().items[0].id;
    for (from, count) in [(MOVED_ON - Duration::days(1), 2), (MOVED_ON, 1)] {
        let preview = w
            .store
            .preview_schedule(&w.hr(), assign(Level::Department, w.team, pattern, from))
            .await
            .unwrap();
        assert_eq!(preview.people_changed, count, "{from}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_department_dissolved_after_the_move_still_decides_the_days_before_it(owner: PgPool) {
    let (w, new) = moved(owner).await;
    let team = w.team;
    seed(&w.owner, format!(
        "INSERT INTO org_unit_revisions (org_id, org_unit_id, version, command_id, actor_id, payload_digest, attributes, receipt) \
         SELECT org_id, org_unit_id, 2, gen_random_uuid(), actor_id, payload_digest, attributes || '{{\"status\": \"dissolved\"}}', receipt \
         FROM org_unit_revisions WHERE org_unit_id = '{team}'"
    )).await;
    for (date, start) in starts(&w, w.people[0]).await {
        assert_eq!(start, if date < MOVED_ON { 540 } else { 420 }, "{date}");
    }
    // It is no longer a place a schedule can be given to, nor a row of the tree.
    let tree = w.store.schedule_tree(&w.hr(), None).await.unwrap();
    assert!(tree.nodes.iter().all(|n| n.id != team));
    assert_eq!(people(&tree, new), 1);
    let pattern = w.store.list_patterns(&w.hr(), false).await.unwrap().items[0].id;
    let refused = w
        .store
        .preview_schedule(&w.hr(), assign(Level::Department, team, pattern, today()))
        .await;
    assert_eq!(super::support::code(refused), "scope_not_found");
}

/// Placed today from the hire date on, or by that act's correction, a person was at the department on the days
/// before the act too: their schedule is the department's, not the company's.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_first_placement_from_the_hire_date_has_the_departments_schedule_from_that_day(
    owner: PgPool,
) {
    let (w, new) = moved(owner).await;
    let (org, admin, placed) = (w.org, w.admin, w.people[1]);
    let act = Uuid::new_v4();
    let mut corrected = "NULL".to_owned();
    for id in [act, Uuid::new_v4()] {
        seed(&w.owner, format!(
            "UPDATE employees SET org_unit_id = '{new}' WHERE id = '{placed}'; \
             UPDATE employment_assignments SET cause = 'HIRE', command_id = '{act}' WHERE employee_id = '{placed}'; \
             INSERT INTO employee_lifecycle_events \
               (org_id, id, employee_id, event_type, to_status, to_org_unit_id, effective_date, comment, created_by, voids_event_id) \
             VALUES ('{org}', '{id}', '{placed}', 'TRANSFER', 'ACTIVE', '{new}', '{MOVED_ON}', 'placed', '{admin}', {corrected})"
        )).await;
        corrected = format!("'{id}'");
        let days = starts(&w, placed).await;
        assert!(
            days.len() == 21 && days.iter().all(|(_, start)| *start == 420),
            "{days:?}"
        );
    }
}

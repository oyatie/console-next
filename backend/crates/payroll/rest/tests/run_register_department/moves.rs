// SPDX-License-Identifier: LicenseRef-Proprietary
//! Only a recorded department change moves someone out of their department.
use serde_json::json;
use sqlx::PgPool;
use time::{Date, macros::date};
use uuid::Uuid;

use super::world::{HIRED, World, names, world};

type Span = (Option<Uuid>, Date, Option<Date>);

async fn spans(w: &World, who: Uuid) -> Vec<Span> {
    sqlx::query_as(
        "SELECT unit_id, valid_from, valid_to FROM employee_department_spans WHERE employee_id=$1 ORDER BY valid_from",
    )
    .bind(who)
    .fetch_all(&w.h.pool)
    .await
    .unwrap()
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn only_a_department_change_ends_the_department(pool: PgPool) {
    let w = world(pool).await;
    let [first, second, _] = w.units;
    let moved_on = date!(2026 - 11 - 10);
    let kept: Vec<Span> = vec![(Some(first), HIRED, None)];
    let moved: Vec<Span> = vec![
        (Some(first), HIRED, Some(moved_on)),
        (Some(second), moved_on, None),
    ];
    let to_second = json!({"to_org_unit_id": second});
    let lead = json!({"to_position": "Lead"});
    let leave = json!({"leave_type": "PERSONAL", "expected_return_date": "2026-11-20"});

    let promoted = w.hire("Promoted").await;
    w.record(promoted, "PROMOTE", "2026-11-10", lead.clone())
        .await;
    let on_leave = w.hire("On leave").await;
    w.record(on_leave, "LEAVE_OF_ABSENCE", "2026-11-10", leave.clone())
        .await;
    let returned = w.hire("Returned").await;
    w.record(returned, "LEAVE_OF_ABSENCE", "2026-11-05", leave)
        .await;
    w.record(returned, "RETURN_FROM_LEAVE", "2026-11-20", json!({}))
        .await;
    let stayed = w.hire("Exit reversed").await;
    let case = w.exit(stayed, "2026-11-10").await;
    w.reverse_exit(case).await;
    let voided = w.hire("Move voided").await;
    let event = w
        .record(voided, "TRANSFER", "2026-11-10", to_second.clone())
        .await;
    w.rescind(voided, event).await;
    let there_and_back = w.hire("There and back").await;
    w.record(there_and_back, "TRANSFER", "2026-11-10", to_second.clone())
        .await;
    w.record(
        there_and_back,
        "TRANSFER",
        "2026-11-10",
        json!({"to_org_unit_id": first}),
    )
    .await;

    let promoted_away = w.hire("Promoted away").await;
    let mut promotion = lead.clone();
    promotion["to_org_unit_id"] = json!(second);
    w.record(promoted_away, "PROMOTE", "2026-11-10", promotion)
        .await;
    let moved_then_promoted = w.hire("Moved then promoted").await;
    w.record(
        moved_then_promoted,
        "TRANSFER",
        "2026-11-10",
        to_second.clone(),
    )
    .await;
    w.record(moved_then_promoted, "PROMOTE", "2026-11-10", lead.clone())
        .await;
    let promoted_then_moved = w.hire("Promoted then moved").await;
    w.record(promoted_then_moved, "PROMOTE", "2026-11-10", lead)
        .await;
    w.record(promoted_then_moved, "TRANSFER", "2026-11-10", to_second)
        .await;
    // Named in words only, the new team is no department anyone holds a grant for.
    let unassigned = w.hire("Unassigned").await;
    w.record(
        unassigned,
        "TRANSFER",
        "2026-11-10",
        json!({"to_org_unit": "Project office"}),
    )
    .await;

    for (who, name) in [
        (promoted, "promoted"),
        (on_leave, "on leave"),
        (returned, "returned from leave"),
        (stayed, "exit reversed"),
        (voided, "move voided"),
    ] {
        assert_eq!(spans(&w, who).await, kept, "{name}");
    }
    // The later record of a day wins, so the person ends the day where they started it.
    let back = spans(&w, there_and_back).await;
    assert!(
        back.iter().all(|span| span.0 == Some(first)) && back.last().unwrap().2.is_none(),
        "{back:?}"
    );
    for (who, name) in [
        (promoted_away, "promoted into another department"),
        (moved_then_promoted, "moved, then promoted the same day"),
        (promoted_then_moved, "promoted, then moved the same day"),
    ] {
        assert_eq!(spans(&w, who).await, moved, "{name}");
    }
    assert_eq!(
        spans(&w, unassigned).await,
        [(Some(first), HIRED, Some(moved_on)), (None, moved_on, None)]
    );

    // The register follows: rows, count and totals of each department, and no one else's.
    w.pay_november().await;
    let first_register = w.register(w.reader(first).await).await.unwrap();
    assert_eq!(
        names(&first_register),
        [
            "Exit reversed",
            "Move voided",
            "On leave",
            "Promoted",
            "Returned",
            "There and back"
        ]
    );
    assert_eq!(first_register["lines_total"], 6);
    assert_eq!(first_register["calculation"]["total_net_won"], 16_200_000);
    let second_register = w.register(w.reader(second).await).await.unwrap();
    assert_eq!(
        names(&second_register),
        [
            "Moved then promoted",
            "Promoted away",
            "Promoted then moved"
        ]
    );
    assert_eq!(second_register["lines_total"], 3);
    assert_eq!(second_register["calculation"]["total_net_won"], 8_100_000);
    assert!(w.register(w.reader(w.units[2]).await).await.is_none());
}

/// Two moves in November, the one of the earlier day recorded last: the run follows the days, for
/// whoever may read a line and for the department on it.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_move_recorded_late_counts_from_its_day(pool: PgPool) {
    let w = world(pool).await;
    let [first, second, between] = [w.units[0], w.units[1], w.beside(w.units[1]).await];
    let who = w.hire("Moved twice").await;
    for (on, unit) in [("2026-12-10", second), ("2026-11-20", between)] {
        w.record(who, "TRANSFER", on, json!({"to_org_unit_id": unit}))
            .await;
    }
    let present: Option<Uuid> =
        sqlx::query_scalar("SELECT org_unit_id FROM employees WHERE id = $1")
            .bind(who)
            .fetch_one(&w.h.pool)
            .await
            .unwrap();
    assert_eq!(present, Some(second));
    let (to_between, to_second) = (date!(2026 - 11 - 20), date!(2026 - 12 - 10));
    assert_eq!(
        spans(&w, who).await,
        [
            (Some(first), HIRED, Some(to_between)),
            (Some(between), to_between, Some(to_second)),
            (Some(second), to_second, None)
        ]
    );
    w.pay_november().await;
    let line: Option<Uuid> =
        sqlx::query_scalar("SELECT org_unit_id FROM payroll_draft_lines WHERE employee_id = $1")
            .bind(who)
            .fetch_one(&w.h.pool)
            .await
            .unwrap();
    assert_eq!(line, Some(between), "the department at the end of November");
    // A line is read by whoever may read its department and the person's present one.
    let reader = w.reader(second).await;
    assert!(w.register(reader).await.is_none());
    w.may_read(reader, first).await;
    assert!(w.register(reader).await.is_none());
    w.may_read(reader, between).await;
    let register = w.register(reader).await.unwrap();
    assert_eq!(names(&register), ["Moved twice"]);
}

/// Typed on 10 December, the act that gave a first place of work, or the hire, counts from the hire
/// date: whoever moved on 5 December was in that department in November. One that replaced a
/// department of a day on record counts from the day it was typed.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_first_placement_counts_from_the_hire_date(pool: PgPool) {
    let w = world(pool).await;
    let [first, second, between] = [w.units[0], w.units[1], w.beside(w.units[1]).await];
    let [placed, hired, replaced] = [
        w.hire("Placed").await,
        w.hire("Hired").await,
        w.hire("Replaced").await,
    ];
    w.seed(format!(
        "UPDATE employee_lifecycle_events SET effective_date='2026-12-10' WHERE employee_id='{hired}'; \
         UPDATE employee_lifecycle_events SET effective_date='2026-12-10', event_type='TRANSFER' \
           WHERE employee_id IN ('{placed}','{replaced}'); \
         UPDATE employment_assignments a SET command_id=l.id FROM employee_lifecycle_events l \
           WHERE l.employee_id=a.employee_id AND a.employee_id IN ('{placed}','{replaced}'); \
         INSERT INTO employee_lifecycle_events (org_id,employee_id,event_type,to_status,to_org_unit_id,effective_date, \
           comment,created_by,created_at) SELECT org_id,employee_id,'TRANSFER',to_status,'{second}','2026-11-20', \
           'synthetic',created_by,created_at-interval '1 hour' FROM employee_lifecycle_events WHERE employee_id='{replaced}'; \
         UPDATE employee_lifecycle_events SET from_org_unit_id='{second}' WHERE employee_id='{replaced}' AND to_org_unit_id='{first}'"
    ))
    .await;
    for who in [placed, hired] {
        let to_between = json!({"to_org_unit_id": between});
        w.record(who, "TRANSFER", "2026-12-05", to_between).await;
    }
    w.pay_november().await;
    // The department on the line, then the present one.
    let lines: Vec<(String, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
        "SELECT e.name, l.org_unit_id, e.org_unit_id FROM payroll_draft_lines l JOIN employees e ON e.id = l.employee_id \
         WHERE e.id = ANY($1) ORDER BY e.name",
    )
    .bind(vec![placed, hired, replaced])
    .fetch_all(&w.h.pool)
    .await
    .unwrap();
    let expected = [
        ("Hired", first, between),
        ("Placed", first, between),
        ("Replaced", second, first),
    ];
    assert_eq!(
        lines,
        expected.map(|(name, line, now)| (name.to_owned(), Some(line), Some(now)))
    );
}

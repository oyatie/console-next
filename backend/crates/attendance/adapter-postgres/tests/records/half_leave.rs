// SPDX-License-Identifier: LicenseRef-Proprietary
//! Approved leave of half a day: both boards name the half, count no lateness or early leave for
//! it and project only the other half. What a month close stores stays as it was.
use console_attendance_adapter_postgres::GridQuery;
use console_attendance_application::CloseMonth;
use console_attendance_application::records_read::{DayRead, GridCell};
use console_attendance_domain::records::{HalfLeave, Mark};
use console_attendance_domain::schedule::DayKind;
use sqlx::PgPool;
use time::{Date, macros::date};

use super::own_month::{linked, on, read, record};
use super::save::{cell, scheduled};
use super::support::{TestReads, World, future, seed};

const MORNING: Date = date!(2026 - 10 - 13);
const AFTERNOON: Date = date!(2026 - 10 - 14);
const LATE_AFTER: Date = date!(2026 - 10 - 15);
const NOT_YET: Date = date!(2026 - 10 - 16);

pub(super) async fn half_day(w: &World, date: Date, half: &str, status: &str) {
    let by = w.admin;
    let decided = match status {
        "pending" => "NULL,NULL,'review_required',ARRAY['missing_calendar'],NULL".to_owned(),
        "approved" => {
            format!("'{by}',statement_timestamp(),'legacy_unverified',ARRAY[]::TEXT[],0.5")
        }
        _ => format!("'{by}',statement_timestamp(),'not_required',ARRAY[]::TEXT[],NULL"),
    };
    let sql = format!(
        "INSERT INTO leave_requests (org_id,branch_id,requester_user_id,subject_employee_id,leave_type,partial_day_period,days,start_date,end_date,status,decided_by,decided_at,charge_state,charge_review_reasons,charge_units) \
         VALUES ('{}','{}',gen_random_uuid(),'{}','half_day','{half}',0.5,'{date}','{date}','{status}',{decided})",
        w.org, w.branches[0], w.people[0]
    );
    seed(&w.owner, sql).await;
}

/// What is worked on each half day: the other half, half an hour less of it, and a half no one approved yet.
const WORKED: [(Date, &str); 4] = [
    (MORNING, "14-18"),
    (AFTERNOON, "9-14"),
    (LATE_AFTER, "14:30-18"),
    (NOT_YET, "14-18"),
];

async fn halves(w: &World) {
    for (date, half, status) in [
        (MORNING, "am", "approved"),
        (AFTERNOON, "pm", "approved"),
        (LATE_AFTER, "am", "approved"),
        (NOT_YET, "am", "pending"),
    ] {
        half_day(w, date, half, status).await;
    }
}

pub(super) async fn october(w: &World, who: usize) -> Vec<GridCell> {
    let query = GridQuery {
        month: "2026-10".into(),
        limit: 100,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    let mut rows = grid.rows.into_iter();
    rows.find(|r| r.employee_id == w.people[who]).unwrap().cells
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_half_day_of_leave_is_neither_late_nor_left_early_on_either_board(owner: PgPool) {
    let (w, me) = linked(owner).await;
    halves(&w).await;
    let cells = WORKED.map(|(date, value)| cell(&w, 0, date, value));
    record(&w, cells.into()).await;

    let own = read(&w, me, "2026-10").await;
    let person = w
        .store
        .person_month(&w.hr(), w.people[0], "2026-10".into())
        .await
        .unwrap();
    let grid = october(&w, 0).await;
    for (date, half, marks, not_worked) in [
        (MORNING, vec![HalfLeave::Am], vec![], 0),
        (AFTERNOON, vec![HalfLeave::Pm], vec![], 0),
        (LATE_AFTER, vec![HalfLeave::Am], vec![Mark::Late], 30),
        (NOT_YET, vec![], vec![Mark::Late], 240),
    ] {
        let mine = on(&own, date);
        assert_eq!((&mine.half_leave, &mine.marks), (&half, &marks), "{date}");
        let day: &DayRead = person.days.iter().find(|d| d.date == date).unwrap();
        assert_eq!((&day.half_leave, &day.marks), (&half, &marks), "{date}");
        let cell = grid.iter().find(|c| c.date == date).unwrap();
        assert_eq!(
            (&cell.half_leave, &cell.marks, cell.not_worked),
            (&half, &marks, not_worked),
            "{date}"
        );
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_coming_half_day_projects_the_other_half(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let first = future();
    let name = first.to_string()[..7].to_owned();
    let days = read(&w, me, &name).await.days;
    let mut coming = days
        .iter()
        .filter(|d| d.date >= first && d.plan.kind == DayKind::Work)
        .map(|d| d.date);
    let (one, both) = (coming.next().unwrap(), coming.next().unwrap());
    half_day(&w, one, "pm", "approved").await;
    half_day(&w, both, "am", "approved").await;
    half_day(&w, both, "pm", "approved").await;
    let own = read(&w, me, &name).await;
    assert_eq!(on(&own, one).expected_minutes, 240);
    assert_eq!(on(&own, both).expected_minutes, 0, "both halves are off");
}

/// A close stores the minutes missing from the schedule, as every close before it did: payroll
/// reads them, and leave of half a day has never been taken out of them.
#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_close_still_stores_every_minute_missing_from_the_schedule(owner: PgPool) {
    let w = scheduled(owner).await;
    halves(&w).await;
    let mut cells = Vec::new();
    for day in october(&w, 0).await {
        if day.plan_kind == DayKind::Work {
            let half = WORKED.iter().find(|(date, _)| *date == day.date);
            cells.push(cell(&w, 0, day.date, half.map_or("=", |(_, v)| v)));
            cells.push(cell(&w, 1, day.date, "="));
        }
    }
    record(&w, cells).await;
    let close = CloseMonth {
        month: "2026-10".into(),
        branch_scope: Some(w.branches[0]),
        attest: true,
    };
    w.store.close_month(&w.hr(), close).await.unwrap();
    let stored: Vec<(Date, i32, i32, i32)> = sqlx::query_as(
        "SELECT work_date, late_minutes, early_minutes, away_minutes FROM attendance_close_snapshot_days \
         WHERE employee_id = $1 AND late_minutes + early_minutes + away_minutes > 0 ORDER BY work_date",
    )
    .bind(w.people[0])
    .fetch_all(&w.owner)
    .await
    .unwrap();
    assert_eq!(
        stored,
        [
            (MORNING, 240, 0, 0),
            (AFTERNOON, 0, 240, 0),
            (LATE_AFTER, 270, 0, 0),
            (NOT_YET, 240, 0, 0),
        ]
    );
}

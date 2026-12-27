// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person's own month: the same evaluation as the manager's board, for their linked record alone.
use console_attendance_application::overtime::{
    NonWorkEvidence, OvertimeAction, OvertimeDecisionInput,
};
use console_attendance_application::own_month::{
    OwnAttendanceMonth, OwnMonthDay, OwnOvertimeStatus,
};
use console_attendance_application::records::{CellInput, CorrectInput};
use console_attendance_application::{SelfAttendanceScope, Week52Tone};
use console_attendance_domain::records::Mark;
use console_kernel_core::BranchId;
use console_platform_test_support::seed_user;
use sqlx::PgPool;
use time::{Date, Duration, macros::date};
use uuid::Uuid;

use super::overtime::allow;
use super::save::{cell, paper, save, scheduled};
use super::support::{TestReads, World, key, seed};

/// The month as the account linked to the first person reads it; HR's own account is the second's.
pub(super) async fn linked(owner: PgPool) -> (World, SelfAttendanceScope) {
    let w = scheduled(owner).await;
    let branch = BranchId::from_uuid(w.branches[0]);
    let user = *seed_user(&w.owner, "Hajun Yun", "MEMBER", branch)
        .await
        .as_uuid();
    for (employee, account) in [(w.people[0], user), (w.people[1], w.admin)] {
        let sql = format!("UPDATE users SET employee_id='{employee}' WHERE id='{account}'");
        seed(&w.owner, sql).await;
    }
    let scope = SelfAttendanceScope {
        org_id: w.org,
        user_id: user,
    };
    (w, scope)
}

/// HR may not record a row of their own: without the link they can record the second person's.
pub(super) async fn unlink_hr(w: &World) {
    let sql = format!("UPDATE users SET employee_id=NULL WHERE id='{}'", w.admin);
    seed(&w.owner, sql).await;
}

pub(super) async fn read(w: &World, scope: SelfAttendanceScope, month: &str) -> OwnAttendanceMonth {
    w.store.own_month(scope, month.into()).await.unwrap()
}

pub(super) async fn record(w: &World, cells: Vec<CellInput>) {
    let saved = w.store.save_entries(&w.hr(), &key(), save(cells)).await;
    saved.unwrap();
}

pub(super) fn on(month: &OwnAttendanceMonth, date: Date) -> &OwnMonthDay {
    month.days.iter().find(|d| d.date == date).unwrap()
}

pub(super) async fn decide(
    w: &World,
    date: Date,
    action: OvertimeAction,
    window: (i32, i32),
    reason: &str,
    non_work: Option<NonWorkEvidence>,
) {
    let input = OvertimeDecisionInput {
        work_date: date,
        from_minutes: window.0,
        to_minutes: window.1,
        action,
        reason: reason.into(),
        non_work,
        cancels_id: None,
    };
    w.store
        .decide_overtime(&w.hr(), w.people[0], &key(), input, allow)
        .await
        .unwrap();
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_worked_month_shows_what_the_board_shows_and_every_decision(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let day = |n: i64| date!(2026 - 10 - 12) + Duration::days(n);
    w.store
        .save_entries(
            &w.hr(),
            &key(),
            save(vec![
                cell(&w, 0, day(0), "9-"),
                cell(&w, 0, day(1), "9-20"),
                cell(&w, 0, day(2), "9-19"),
                cell(&w, 0, day(3), "9-19"),
                cell(&w, 0, day(4), "9-19"),
                cell(&w, 2, day(1), "9-21"),
            ]),
        )
        .await
        .unwrap();
    let saved = w
        .store
        .person_month(&w.hr(), w.people[0], "2026-10".into())
        .await
        .unwrap();
    let entry = |date: Date| {
        saved
            .history
            .iter()
            .find(|h| h.date == date)
            .unwrap()
            .entry
            .id
    };
    decide(
        &w,
        day(2),
        OvertimeAction::PostApproved,
        (1080, 1140),
        "Delivery deadline",
        None,
    )
    .await;
    let proof = NonWorkEvidence {
        entry_id: entry(day(3)),
        reason_code: "PERSONAL_PRESENCE".into(),
        evidence_ref: "Gate log 12".into(),
        written_notice_on: day(3),
    };
    decide(
        &w,
        day(3),
        OvertimeAction::NotWork,
        (1080, 1140),
        "Private errand",
        Some(proof),
    )
    .await;
    let fix = CorrectInput {
        value: "9-18".into(),
        long_span_confirmed: false,
        reason: "Checked against the gate log".into(),
        evidence: paper(),
        hours: None,
        approves_minutes: 0,
    };
    w.store
        .correct_entry(&w.hr(), &key(), entry(day(4)), fix)
        .await
        .unwrap();

    let own = read(&w, me, "2026-10").await;
    assert_eq!(own.employee_id, Some(w.people[0]));
    let board = w
        .store
        .person_month(&w.hr(), w.people[0], "2026-10".into())
        .await
        .unwrap();
    for shown in &board.days {
        let mine = on(&own, shown.date);
        assert_eq!(
            (
                mine.plan.kind,
                &mine.marks,
                mine.approved_minutes,
                mine.waiting_minutes
            ),
            (
                shown.plan.kind,
                &shown.marks,
                shown.recognition.approved,
                shown.recognition.excess_open
            ),
            "{}",
            shown.date
        );
    }
    assert_eq!(on(&own, day(0)).worked_minutes, None, "no clock-out yet");
    assert_eq!(on(&own, day(0)).marks, [Mark::MissingOut]);
    let worked: Vec<_> = (1..5).map(|n| on(&own, day(n)).worked_minutes).collect();
    assert_eq!(worked, [Some(600), Some(540), Some(480), Some(480)]);

    // Whole weeks, from the Monday before the first to the Sunday after the last day of the month.
    assert_eq!(own.days.first().unwrap().date, date!(2026 - 09 - 28));
    assert_eq!(own.days.last().unwrap().date, date!(2026 - 11 - 01));
    let week = own.weeks.iter().find(|x| x.week_start == day(0)).unwrap();
    assert_eq!((week.worked_minutes, week.projected_minutes), (2100, 2100));
    assert_eq!(
        (week.standard_minutes, week.limit_minutes),
        (2400, Some(3120))
    );
    // The day with no clock-out could still take the week over its line.
    assert_eq!((week.uncounted_days, week.tone), (1, Week52Tone::Unknown));

    let rows: Vec<_> = own
        .overtime
        .iter()
        .map(|o| {
            (
                o.date,
                o.status,
                o.from_minutes,
                o.minutes,
                o.reason.as_deref(),
            )
        })
        .collect();
    use OwnOvertimeStatus as S;
    assert_eq!(
        rows,
        [
            (day(1), S::Waiting, Some(1080), 120, None),
            (day(3), S::NotWork, Some(1080), 60, Some("Private errand")),
            (
                day(2),
                S::Approved,
                Some(1080),
                60,
                Some("Delivery deadline")
            ),
        ],
        "what still waits comes first, then the newest decision"
    );
    assert!(own.overtime[0].decided_at.is_none() && own.overtime[1].decided_at.is_some());
    let [fixed] = own.corrections.as_slice() else {
        panic!("one correction: {:?}", own.corrections)
    };
    let end = |e: &Option<console_attendance_application::own_month::OwnEntry>| {
        e.as_ref().unwrap().segments[0].end
    };
    assert_eq!(
        (fixed.date, end(&fixed.before), end(&fixed.after)),
        (day(4), 1140, 1080)
    );
    assert_eq!(
        fixed.reason.as_deref(),
        Some("Checked against the gate log")
    );

    // The projection names nobody: not the person who decided, nor the reader's own record.
    let json = serde_json::to_string(&own).unwrap();
    for leaked in [
        "employee",
        "_by",
        "Jiho Moon",
        "Hajun Yun",
        "evidence",
        "Gate log",
    ] {
        assert!(!json.contains(leaked), "{leaked}");
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_day_shows_how_much_of_what_counts_was_at_night(owner: PgPool) {
    let (w, me) = linked(owner).await;
    let day = |n: i64| date!(2026 - 10 - 12) + Duration::days(n);
    record(
        &w,
        vec![cell(&w, 0, day(0), "9-23"), cell(&w, 0, day(1), "9-23")],
    )
    .await;
    let (hr, month) = (w.hr(), "2026-10".to_owned());
    let saved = w.store.person_month(&hr, w.people[0], month).await.unwrap();
    let proof = NonWorkEvidence {
        entry_id: saved
            .history
            .iter()
            .find(|h| h.date == day(1))
            .unwrap()
            .entry
            .id,
        reason_code: "PERSONAL_PRESENCE".into(),
        evidence_ref: "Gate log 13".into(),
        written_notice_on: day(1),
    };
    let (action, late) = (OvertimeAction::NotWork, (1080, 1380));
    decide(&w, day(1), action, late, "Waited for a lift", Some(proof)).await;

    let own = read(&w, me, "2026-10").await;
    let shown = |n: i64| {
        (
            on(&own, day(n)).worked_minutes,
            on(&own, day(n)).night_minutes,
        )
    };
    assert_eq!(shown(0), (Some(780), 60), "worked, and still to be decided");
    assert_eq!(shown(1), (Some(480), 0), "the evening was no work");
    let json = serde_json::to_value(on(&own, day(1))).unwrap();
    assert!(json.get("night_minutes").is_none(), "no zero on the wire");
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn an_account_with_no_record_reads_an_empty_month(owner: PgPool) {
    let w = scheduled(owner).await;
    let nobody = SelfAttendanceScope {
        org_id: w.org,
        user_id: Uuid::new_v4(),
    };
    let own = read(&w, nobody, "2026-10").await;
    assert_eq!(own.employee_id, None);
    assert!(own.days.is_empty() && own.weeks.is_empty() && own.overtime.is_empty());
    for month in ["2026-13", "9999-12"] {
        assert!(
            w.store.own_month(nobody, month.into()).await.is_err(),
            "{month}"
        );
    }
}

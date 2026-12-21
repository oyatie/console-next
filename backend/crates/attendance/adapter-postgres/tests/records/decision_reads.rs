// SPDX-License-Identifier: LicenseRef-Proprietary
use super::save::{cell, save, scheduled};
use super::support::{TestReads, World, key, seed};
use console_attendance_adapter_postgres::{BoardQuery, BoardReadAccess, GridQuery};
use console_attendance_application::overtime::{OvertimeEvidenceKind, OvertimeWorkSource};
use console_attendance_application::records::PreviewInput;
use console_attendance_application::records_read::DayRead;
use console_attendance_domain::records::IntervalReason;
use sqlx::PgPool;
use time::macros::date;
use uuid::Uuid;

pub(super) async fn exception(w: &World, start: i32, end: i32) -> Uuid {
    let id = Uuid::new_v4();
    // rls-arming: ok owner seeds a bounded exception for the command under test.
    sqlx::query("INSERT INTO attendance_exceptions
        (id,org_id,employee_id,work_date,from_minutes,to_minutes,workplace_id,due_on,kind,code,detail,created_by,idempotency_key,request_fingerprint)
        VALUES ($1,$2,$3,'2026-10-06',$4,$5,$6,'2026-10-09','UNAPPROVED_OVERTIME',$7,'test',$8,$7,repeat('a',64))")
        .bind(id).bind(w.org).bind(w.people[0]).bind(start).bind(end)
        .bind(w.workplaces[0]).bind(id.to_string()).bind(w.admin).execute(&w.owner).await.unwrap();
    id
}

fn assert_day(day: &DayRead) {
    let r = day.recognition;
    assert_eq!(
        (
            r.recognised,
            r.prior_approved,
            r.post_approved,
            r.not_work,
            r.excess_open
        ),
        (585, 30, 45, 15, 30)
    );
    assert!(r.over_cap);
    let outside: Vec<_> = day
        .intervals
        .iter()
        .filter(|i| i.start >= 1080)
        .map(|i| (i.start, i.end, i.reason_code))
        .collect();
    assert_eq!(
        outside,
        [
            (1080, 1110, IntervalReason::PriorApprovedOvertime),
            (1110, 1125, IntervalReason::ConfirmedNotWork),
            (1125, 1170, IntervalReason::PostApprovedOvertime),
            (1170, 1200, IntervalReason::OpenOvertime),
        ]
    );
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn scoped_decisions_follow_actual_work_through_preview_day_month_and_week(owner: PgPool) {
    let w = scheduled(owner).await;
    let (org, actor, employee, other) = (w.org, w.admin, w.people[0], w.people[1]);
    let date = date!(2026 - 10 - 06);
    seed(&w.owner, format!("
        INSERT INTO attendance_overtime_approvals
          (org_id,employee_id,approver_employee_id,work_date,from_minutes,to_minutes,method_code,evidence,recorded_by)
        VALUES ('{org}','{employee}','{other}','2026-10-06',710,790,'IN_APP','[]','{actor}'),
               ('{org}','{employee}','{other}','2026-10-06',1080,1120,'IN_APP','[]','{actor}'),
               ('{org}','{employee}','{other}','2026-10-06',1170,1200,'IN_APP','[]','{actor}'),
               ('{org}','{other}','{employee}','2026-10-06',1080,1200,'IN_APP','[]','{actor}');
        INSERT INTO attendance_overtime_approvals
          (org_id,employee_id,approver_employee_id,work_date,from_minutes,to_minutes,method_code,evidence,recorded_by,cancels_id)
        SELECT org_id,employee_id,approver_employee_id,work_date,from_minutes,to_minutes,method_code,evidence,recorded_by,id
          FROM attendance_overtime_approvals WHERE org_id='{org}' AND from_minutes=1170;
    ")).await;
    for (start, end, action, reason) in [
        (1110, 1125, "NOT_WORK", "PERSONAL_PRESENCE"),
        (1115, 1140, "POST_APPROVAL", "WORK_CONFIRMED"),
        (1155, 1170, "PAID_OVER_CAP", "STATUTORY_CAP_EXCEEDED"),
    ] {
        let id = exception(&w, start, end).await;
        seed(&w.owner,format!("
            INSERT INTO attendance_exception_resolutions
                (org_id,exception_id,action,reason,reason_code,evidence,worker_notice_via,actor_user_id)
            VALUES ('{org}','{id}','{action}','test','{reason}','[{{\"kind\":\"PAPER_SHEET\",\"note\":\"evidence\"}}]','IN_APP','{actor}');
            UPDATE attendance_exceptions SET status='RESOLVED' WHERE org_id='{org}' AND id='{id}';
        ")).await;
    }
    // Only the first legacy decision identifies its full interval, by its exact
    // minutes; the second, an hours-only row of an earlier release, does not.
    for (start, end, column, value) in [
        (1140, 1155, "ot_minutes", "15"),
        (1170, 1200, "ot_hours", "10/60.0"),
    ] {
        let id = exception(&w, start, end).await;
        // Historical bounded records predate the verified post-work command.
        seed(
            &w.owner,
            format!(
                "INSERT INTO attendance_exception_resolutions
              (org_id,exception_id,action,reason,linked_work_ref,{column},actor_user_id)
            VALUES ('{org}','{id}','APPROVE_OVERTIME','verified','work',{value},'{actor}');
            UPDATE attendance_exceptions SET status='RESOLVED' WHERE org_id='{org}' AND id='{id}';"
            ),
        )
        .await;
    }
    let preview = w
        .store
        .preview_entries(
            &w.hr(),
            PreviewInput {
                cells: vec![cell(&w, 0, date, "9-20")],
            },
        )
        .await
        .unwrap();
    assert_day(preview.cells[0].after.as_ref().unwrap());
    w.store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, date, "9-20")]))
        .await
        .unwrap();
    let board = w
        .store
        .day_board(
            &w.hr(),
            BoardQuery {
                date: Some(date),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_day(
        &board
            .groups
            .iter()
            .flat_map(|g| &g.rows)
            .find(|p| p.employee_id == employee)
            .unwrap()
            .day,
    );
    let month = w
        .store
        .person_month(&w.hr(), employee, "2026-10".into())
        .await
        .unwrap();
    assert_day(month.days.iter().find(|d| d.date == date).unwrap());
    let entry_id = month
        .days
        .iter()
        .find(|d| d.date == date)
        .unwrap()
        .entry
        .as_ref()
        .unwrap()
        .id;
    // rls-arming: ok owner identifies the original immutable receipts for the runtime-role verification.
    let sources=sqlx::query_as::<_,(i32,Uuid)>("SELECT from_minutes,id FROM attendance_overtime_approvals WHERE org_id=$1 AND employee_id=$2 AND cancels_id IS NULL
       UNION ALL SELECT e.from_minutes,r.id FROM attendance_exceptions e JOIN attendance_exception_resolutions r ON (r.org_id,r.exception_id)=(e.org_id,e.id) WHERE e.org_id=$1 AND e.employee_id=$2")
        .bind(org).bind(employee).fetch_all(&w.owner).await.unwrap();
    for (source_start, start, end, evidence_kind, covered) in [
        (710, 720, 780, OvertimeEvidenceKind::Decision, false),
        (1080, 1080, 1110, OvertimeEvidenceKind::Decision, true),
        (1080, 1100, 1120, OvertimeEvidenceKind::Decision, false),
        (
            1115,
            1115,
            1140,
            OvertimeEvidenceKind::ExceptionResolution,
            false,
        ),
        (
            1115,
            1125,
            1140,
            OvertimeEvidenceKind::ExceptionResolution,
            true,
        ),
        (
            1140,
            1140,
            1155,
            OvertimeEvidenceKind::ExceptionResolution,
            true,
        ),
        (
            1155,
            1155,
            1170,
            OvertimeEvidenceKind::ExceptionResolution,
            true,
        ),
    ] {
        let evidence_id = sources
            .iter()
            .find(|(minute, _)| *minute == source_start)
            .unwrap()
            .1;
        let claim = OvertimeWorkSource {
            employee_id: employee,
            work_date: date,
            entry_id,
            from_minutes: start,
            to_minutes: end,
            evidence_kind,
            evidence_id,
        };
        assert_eq!(
            super::overtime_source::verified(&w, &claim).await,
            covered,
            "{start}–{end}"
        );
    }
    let register = w
        .store
        .overtime_decisions(&w.hr(), employee, date, |_| {
            Box::pin(async { Ok(Box::new(|_| Ok(true)) as BoardReadAccess) })
        })
        .await
        .unwrap();
    for (start, end, state) in [
        (1080, 1110, "APPROVED"),
        (1110, 1115, "EXCLUDED"),
        (1140, 1155, "APPROVED"),
        (1170, 1200, "OPEN"),
    ] {
        let row = register
            .sources
            .iter()
            .find(|r| r.from_minutes == start && r.to_minutes == end)
            .unwrap();
        assert_eq!(row.settlement_state, state);
        if state == "APPROVED" {
            assert!(row.evidence_id.is_some());
        }
    }
    let grid = w
        .store
        .month_grid(
            &w.hr(),
            GridQuery {
                month: "2026-10".into(),
                limit: 100,
                ..Default::default()
            },
        )
        .await
        .unwrap();
    let totals = &grid
        .rows
        .iter()
        .find(|r| r.employee_id == employee)
        .unwrap()
        .totals;
    assert_eq!(
        (totals.recognised, totals.approved, totals.unrecognised),
        (585, 75, 30)
    );
    let week = w
        .store
        .week52_inputs(&w.hr(), date!(2026 - 10 - 05), None, |_| {
            Box::pin(async { Ok(Box::new(|_| Ok(true)) as BoardReadAccess) })
        })
        .await
        .unwrap();
    let row = week.iter().find(|r| r.employee_id == employee).unwrap();
    assert_eq!(
        (row.recognized_minutes, row.overtime_minutes),
        (Some(585), Some(105))
    );
}

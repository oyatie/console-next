// SPDX-License-Identifier: LicenseRef-Proprietary
use super::*;
use console_attendance_application::records::{
    CellInput, EntrySource, Evidence, EvidenceKind, SaveInput,
};
use console_attendance_domain::schedule::Level;
#[path = "../../../../attendance/adapter-postgres/tests/schedule/support.rs"]
mod attendance;
use attendance::TestReads;

async fn closed(
    pool: &PgPool,
    rt: &PgPool,
    keys: &Keys,
    token: &str,
    actor: UserId,
    employee: Uuid,
) -> Uuid {
    let org = OrgId::one();
    let run = seed_run(pool, org, actor).await;
    sqlx::query("INSERT INTO payroll_draft_lines(org_id,run_id,employee_id,employee_source_key,
        employee_display_name,employee_company,attendance_event_count) VALUES($1,$2,$3,'pay-worker','Employee','SAE',1)")
        .bind(org.as_uuid()).bind(run).bind(employee).execute(pool).await.unwrap();
    let (status, detail) = send(
        rt,
        keys,
        "POST",
        &format!("/api/v1/payroll/runs/{run}/close-attendance"),
        token,
        Some(json!({"attest":true})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{detail}");
    run
}

async fn recorded_day(w: &attendance::World, employee: Uuid, date: time::Date) -> Uuid {
    let caller = w.hr();
    let (pattern, _) = w
        .store
        .create_pattern(&caller, &attendance::key(), attendance::office("Office"))
        .await
        .unwrap();
    w.store
        .assign_schedule(
            &caller,
            &attendance::key(),
            attendance::assign(
                Level::Workplace,
                w.workplaces[0],
                pattern.id,
                date!(2026 - 01 - 01),
            ),
        )
        .await
        .unwrap();
    entry_on(w, employee, date, "9-19").await
}

async fn entry_on(w: &attendance::World, employee: Uuid, date: time::Date, value: &str) -> Uuid {
    let caller = w.hr();
    let input = SaveInput {
        cells: vec![CellInput {
            employee_id: employee,
            work_date: date,
            value: value.into(),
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
    w.store
        .save_entries(&caller, &attendance::key(), input)
        .await
        .unwrap();
    let month = w
        .store
        .person_month(&caller, employee, date.to_string()[..7].into())
        .await
        .unwrap();
    month
        .days
        .iter()
        .find(|d| d.date == date)
        .unwrap()
        .entry
        .as_ref()
        .unwrap()
        .id
}

pub(super) async fn approved_hour(pool: &PgPool) -> (Uuid, Uuid, Uuid) {
    let w = attendance::world(pool.clone()).await;
    let employee = w.people[0];
    // Payslips must print the registered employer at period end.
    sqlx::query(
        "INSERT INTO business_registrations (org_id,id,legal_entity_id,brn,created_change_mode)
         VALUES ($1,gen_random_uuid(),$2,$3,'MIGRATION')",
    )
    .bind(w.org)
    .bind(w.entity)
    .bind(console_kernel_core::kr::synthetic::brn(81, 2).replace('-', ""))
    .execute(pool)
    .await
    .unwrap();
    let date = date!(2026 - 06 - 02);
    let entry = recorded_day(&w, employee, date).await;
    let evidence = approved_on(&w, employee, date).await;
    (employee, entry, evidence)
}

/// The approval of the hour from 18:00 on `date`.
async fn approved_on(w: &attendance::World, employee: Uuid, date: time::Date) -> Uuid {
    sqlx::query_scalar("INSERT INTO attendance_overtime_approvals
        (org_id,employee_id,approver_employee_id,work_date,from_minutes,to_minutes,method_code,evidence,recorded_by)
        VALUES ($1,$2,$3,$4,1080,1140,'IN_APP','[]',$5) RETURNING id")
        .bind(w.org).bind(employee).bind(w.people[1]).bind(date).bind(w.admin).fetch_one(&w.owner).await.unwrap()
}

#[path = "carried_overtime_nonwork.rs"]
mod carried_nonwork;
#[path = "declared_day_payroll.rs"]
mod declared_day;
#[path = "overtime_lock_order.rs"]
mod lock_order;
#[path = "overtime_paid_before.rs"]
mod paid_before;
#[path = "recalculated_exception.rs"]
mod recalculated_exception;
#[path = "rejected_overtime_hold.rs"]
mod rejected_hold;
#[path = "unrecorded_days.rs"]
mod unrecorded_days;

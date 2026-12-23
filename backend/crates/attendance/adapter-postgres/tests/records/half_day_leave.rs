// SPDX-License-Identifier: LicenseRef-Proprietary
//! Two approved half days of leave on one day are a day off work; one of them still owes a record for the
//! half worked.
use console_attendance_adapter_postgres::GridQuery;
use console_attendance_domain::records::OffWork;
use sqlx::PgPool;
use time::macros::date;

use super::save::scheduled;
use super::support::{TestReads, seed};

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn two_half_days_on_one_day_owe_no_record(owner: PgPool) {
    let w = scheduled(owner).await;
    let (org, admin, branch, yoon) = (w.org, w.admin, w.branches[0], w.people[0]);
    let (both, one, undecided) = (
        date!(2026 - 10 - 13),
        date!(2026 - 10 - 14),
        date!(2026 - 10 - 15),
    );
    for (day, half) in [(both, "am"), (both, "pm"), (one, "am"), (undecided, "am")] {
        seed(
            &w.owner,
            format!(
                "INSERT INTO leave_requests (org_id,branch_id,requester_user_id,subject_employee_id,leave_type,partial_day_period,days,start_date,end_date,status,decided_by,decided_at,charge_state,charge_review_reasons,charge_units) \
                 VALUES ('{org}','{branch}',gen_random_uuid(),'{yoon}','half_day','{half}',1,'{day}','{day}','approved','{admin}',statement_timestamp(),'legacy_unverified',ARRAY[]::TEXT[],0.5);"
            ),
        )
        .await;
    }
    seed(
        &w.owner,
        format!(
            "INSERT INTO leave_requests (org_id,branch_id,requester_user_id,subject_employee_id,leave_type,partial_day_period,days,start_date,end_date,status,charge_state,charge_review_reasons) \
             VALUES ('{org}','{branch}',gen_random_uuid(),'{yoon}','half_day','pm',1,'{undecided}','{undecided}','pending','review_required',ARRAY['missing_calendar']);"
        ),
    )
    .await;
    let query = GridQuery {
        month: "2026-10".into(),
        limit: 100,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), query).await.unwrap();
    let row = grid
        .rows
        .iter()
        .find(|row| row.employee_id == yoon)
        .unwrap();
    let off: Vec<_> = row
        .cells
        .iter()
        .filter_map(|cell| Some((cell.date, cell.off_work?)))
        .collect();
    assert_eq!(off, [(both, OffWork::AnnualLeave)]);
}

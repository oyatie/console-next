// SPDX-License-Identifier: LicenseRef-Proprietary
//! The weekly hours list shows the overtime the board shows for the same days.
use super::save::{cell, save, scheduled};
use super::support::{TestReads, key, seed};
use console_attendance_adapter_postgres::{BoardQuery, BoardReadAccess};
use sqlx::PgPool;
use time::macros::date;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn weekly_overtime_counts_the_week_as_the_board_does(owner: PgPool) {
    let w = scheduled(owner).await;
    super::recognition_rule::weekly_limit_from(&w, date!(2026 - 10 - 01)).await;
    let monday = date!(2026 - 10 - 12);
    // The first person's contract is for 30 hours and they work 35, all of them scheduled; the
    // second works 40, the last 8 on a day off.
    seed(
        &w.owner,
        format!(
            "INSERT INTO employee_contracts (org_id, employee_id, command_id, kind, start_date, wage_won, \
               pay_unit, weekly_minutes, created_by) \
             VALUES ('{org}', '{part_time}', gen_random_uuid(), 'PART_TIME', '2026-01-01', 12000, 'HOURLY', 1800, '{admin}')",
            org = w.org, part_time = w.people[0], admin = w.admin,
        ),
    )
    .await;
    let on = |who, offset, value| cell(&w, who, monday + time::Duration::days(offset), value);
    let mut cells: Vec<_> = (0..5).map(|day| on(0, day, "9:00-17:00")).collect();
    cells.extend((0..4).map(|day| on(1, day, "=")));
    cells.push(on(1, 5, "9:00-17:00"));
    w.store
        .save_entries(&w.hr(), &key(), save(cells))
        .await
        .unwrap();
    let rows = w
        .store
        .week52_inputs(&w.hr(), monday, None, |_| {
            Box::pin(async { Ok(Box::new(|_| Ok(true)) as BoardReadAccess) })
        })
        .await
        .unwrap();
    for (who, minutes) in [(0, (2100, 300)), (1, (2400, 0))] {
        let row = rows.iter().find(|r| r.employee_id == w.people[who]);
        let row = row.unwrap();
        assert_eq!(
            (row.recognized_minutes, row.overtime_minutes),
            (Some(minutes.0), Some(minutes.1)),
            "person {who}"
        );
        let mut on_board = 0;
        for offset in 0..7 {
            let query = BoardQuery {
                date: Some(monday + time::Duration::days(offset)),
                all_rows: true,
                ..Default::default()
            };
            let board = w.store.day_board(&w.hr(), query).await.unwrap();
            on_board += board
                .groups
                .iter()
                .flat_map(|g| &g.rows)
                .filter(|r| r.employee_id == w.people[who])
                .filter_map(|r| r.day.planned_vs_actual.as_ref())
                .map(|p| i64::from(p.overtime_minutes))
                .sum::<i64>();
        }
        assert_eq!(on_board, minutes.1, "the board's week of person {who}");
    }
}

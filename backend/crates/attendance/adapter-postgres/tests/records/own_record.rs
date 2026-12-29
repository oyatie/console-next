// SPDX-License-Identifier: LicenseRef-Proprietary
//! A person's own days are recorded by somebody else, unless nobody else may.

use console_attendance_adapter_postgres::{BoardQuery, GridQuery, ScheduleStoreError};
use console_attendance_application::overtime::DeclaredOvertimeDecisionInput;
use console_attendance_application::punch_import::{ParsedPunchRow, PunchBatchImportReceipt};
use console_attendance_application::records::{CorrectInput, PreviewInput, UndoInput, VoidInput};
use console_attendance_domain::records::Mark;
use serde_json::{Value, json};
use sqlx::PgPool;
use time::Date;
use uuid::Uuid;

use super::declared::{THU, TUE, WED, allow, day};
use super::save::{cell, paper, save, scheduled};
use super::support::{TestReads, World, key, second_holder, seed};

/// The clerk is the second person on the roster, and nobody else has an account.
async fn clerk(owner: PgPool) -> World {
    let mut w = scheduled(owner).await;
    w.store = w.store.clone().with_declared_hours(true);
    let (own, admin) = (w.people[1], w.admin);
    let link = format!("UPDATE users SET employee_id = '{own}' WHERE id = '{admin}'");
    seed(&w.owner, link).await;
    w
}

/// What the month and the day say of the clerk's own row; of everybody else's they say nothing.
async fn told(w: &World) -> [(bool, bool); 2] {
    let grid = GridQuery {
        month: "2026-10".into(),
        limit: 100,
        ..Default::default()
    };
    let board = BoardQuery {
        date: Some(TUE),
        all_rows: true,
        ..Default::default()
    };
    let grid = w.store.month_grid(&w.hr(), grid).await.unwrap();
    let board = w.store.day_board(&w.hr(), board).await.unwrap();
    let month = grid
        .rows
        .iter()
        .map(|r| (r.employee_id, (r.own, r.own_alone)));
    let days = board.groups.iter().flat_map(|g| &g.rows);
    let days = days.map(|r| (r.employee_id, (r.own, r.own_alone)));
    [month.collect::<Vec<_>>(), days.collect()].map(|rows| {
        assert_eq!(rows.len(), 3);
        let (own, others): (Vec<_>, Vec<_>) = rows.iter().partition(|(id, _)| *id == w.people[1]);
        assert!(others.iter().all(|(_, said)| *said == (false, false)));
        own[0].1
    })
}

/// The days of the clerk's own that ask for a review, a write each.
async fn reviews(w: &World) -> Vec<Value> {
    sqlx::query_scalar(
        "SELECT after_snap->'work_dates' FROM audit_events WHERE org_id = $1 AND target_id = $2 \
           AND action = 'authz.own_record.break_glass' AND after_snap->'review_required' = 'true' ORDER BY occurred_at",
    )
    .bind(w.org)
    .bind(w.people[1].to_string())
    .fetch_all(&w.owner)
    .await
    .unwrap()
}

fn fix(value: &str) -> CorrectInput {
    let evidence = json!({ "kind": "PAPER_SHEET" });
    serde_json::from_value(
        json!({ "value": value, "reason": "Signed sheet", "evidence": evidence }),
    )
    .unwrap()
}

fn gone() -> VoidInput {
    VoidInput {
        reason: "Wrong day".into(),
        evidence: paper(),
    }
}

fn undo() -> UndoInput {
    UndoInput {
        reason: "Wrong sheet".into(),
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_only_clerk_records_their_own_days_and_their_overtime_waits(owner: PgPool) {
    let w = clerk(owner).await;
    assert_eq!(told(&w).await, [(false, true); 2]);

    // Whatever the clerk may approve, neither the preview nor the save approves a minute of theirs.
    let typed = [(0, TUE, "9-18"), (1, TUE, "8h+2"), (1, WED, "9-20")];
    let cells = typed.map(|(who, date, value)| cell(&w, who, date, value));
    let preview = PreviewInput {
        cells: cells.to_vec(),
    };
    let store = &w.store;
    let hr = w.hr();
    let preview = store.preview_entries_approving(&hr, preview, allow).await;
    let preview = preview.unwrap();
    assert_eq!((preview.ok, preview.refused), (3, 0));
    assert!(preview.cells.iter().all(|c| c.approves_minutes == 0));
    store
        .save_entries_approving(&hr, &key(), save(cells.to_vec()), allow)
        .await
        .unwrap();
    for date in [TUE, WED] {
        let (open, approved, marks, _) = day(&w, 1, date).await;
        assert_eq!((open, approved), (120, 0), "{date}");
        assert!(marks.contains(&Mark::UnapprovedExcess), "{date}");
    }
    let entry_id = day(&w, 1, TUE).await.3;
    let approval = DeclaredOvertimeDecisionInput {
        work_date: TUE,
        entry_id,
        reason: "Own overtime".into(),
        cancels_id: None,
    };
    let approval = store
        .decide_declared_overtime(&hr, w.people[1], &key(), approval, allow)
        .await;
    assert!(matches!(approval, Err(ScheduleStoreError::Forbidden)));
    assert_eq!(day(&w, 1, TUE).await.0, 120);

    // A correction, a removal and taking a save back ask for one more each, a colleague's day for none.
    let entry = day(&w, 1, WED).await.3;
    store
        .correct_entry(&hr, &key(), entry, fix("9-18"))
        .await
        .unwrap();
    store
        .void_entry(&hr, &key(), entry_id, gone())
        .await
        .unwrap();
    let both = save(vec![cell(&w, 0, THU, "9-18"), cell(&w, 1, THU, "9-18")]);
    let (saved, _) = store.save_entries(&hr, &key(), both).await.unwrap();
    store.undo_batch(&hr, saved.batch_id, undo()).await.unwrap();
    let other = save(vec![cell(&w, 0, THU, "9-18")]);
    let (saved, _) = store.save_entries(&hr, &key(), other).await.unwrap();
    store.undo_batch(&hr, saved.batch_id, undo()).await.unwrap();
    let (tue, wed, thu) = ("2026-10-06", "2026-10-07", "2026-10-08");
    let asked = [
        json!([tue, wed]),
        json!([wed]),
        json!([tue]),
        json!([thu]),
        json!([thu]),
    ];
    assert_eq!(reviews(&w).await, asked);
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_second_holder_who_appears_meanwhile_takes_the_own_row_over(owner: PgPool) {
    let w = clerk(owner).await;
    let (store, hr) = (&w.store, w.hr());
    let own = |date| save(vec![cell(&w, 1, date, "9-18")]);
    let (saved, _) = store.save_entries(&hr, &key(), own(TUE)).await.unwrap();
    // The page was read while the clerk was alone.
    assert_eq!(told(&w).await, [(false, true); 2]);
    let second = second_holder(&w).await;

    let refused =
        |e| matches!(e, ScheduleStoreError::CellsRefused(c) if c[0].code == Some("own_row"));
    let entry = day(&w, 1, TUE).await.3;
    let save = store.save_entries(&hr, &key(), own(WED)).await;
    assert!(refused(save.unwrap_err()));
    let corrected = store.correct_entry(&hr, &key(), entry, fix("9-19")).await;
    assert!(refused(corrected.unwrap_err()));
    let removed = store.void_entry(&hr, &key(), entry, gone()).await;
    assert!(refused(removed.unwrap_err()));
    let undone = store.undo_batch(&hr, saved.batch_id, undo()).await;
    assert!(matches!(
        undone,
        Err(ScheduleStoreError::Invalid("own_row"))
    ));
    assert_eq!(told(&w).await, [(true, false); 2]);
    assert_eq!(reviews(&w).await.len(), 1);

    // An account that is switched off records nothing.
    let leaves = format!("UPDATE users SET is_active = false WHERE id = '{second}'");
    seed(&w.owner, leaves).await;
    assert_eq!(told(&w).await, [(false, true); 2]);
    store.save_entries(&hr, &key(), own(WED)).await.unwrap();
    assert_eq!(reviews(&w).await.len(), 2);
}

/// A terminal's file with nine to six on this day for these people.
async fn load(w: &World, who: &[usize], work_date: Date) -> PunchBatchImportReceipt {
    let rows = who.iter().zip(2..).map(|(i, row_number)| ParsedPunchRow {
        row_number,
        employee_id: Some(w.people[*i]),
        employee_number: None,
        employee_name: None,
        work_date,
        clock_in_minutes: 540,
        clock_out_minutes: Some(1080),
    });
    let (hr, rows, name) = (w.hr(), rows.collect(), "clock.csv".to_owned());
    let (no_errors, no_spans) = (Vec::new(), Vec::new());
    w.store
        .import_punch_batch(&hr, &key(), name, None, false, rows, no_errors, no_spans)
        .await
        .unwrap()
        .0
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn the_only_clerks_own_day_in_a_clock_file_asks_for_a_review_too(owner: PgPool) {
    let w = clerk(owner).await;
    let saved = load(&w, &[0, 1], TUE).await;
    assert_eq!((saved.committed, saved.imported_cells), (true, 2));
    assert_eq!(reviews(&w).await, [json!(["2026-10-06"])]);

    second_holder(&w).await;
    let refused = load(&w, &[0, 1], WED).await;
    assert!(!refused.committed);
    assert_eq!((refused.errors.len(), refused.errors[0].row_number), (1, 3));
    assert_eq!(refused.errors[0].code, "own_row");
    assert_eq!(reviews(&w).await.len(), 1);
}

/// One more account with this right to attendance, over the company or at one workplace, that
/// starts in so many days.
async fn colleague(w: &World, level: &str, workplace: Option<Uuid>, starts: i32) -> Uuid {
    let (id, role) = (Uuid::new_v4(), Uuid::new_v4());
    let (org, admin) = (w.org, w.admin);
    let scope = workplace.map_or("'TENANT', NULL".to_owned(), |at| {
        format!("'WORKPLACE', '{at}'")
    });
    seed(&w.owner, format!(
        "INSERT INTO persons (org_id, id) VALUES ('{org}', '{id}');
         INSERT INTO users (id, org_id, display_name, roles, person_id)
           VALUES ('{id}', '{org}', 'Colleague Synthetic', '{{}}', '{id}');
         INSERT INTO access_roles (org_id, id, name_ko, status, version, created_by)
           VALUES ('{org}', '{role}', 'Role {role}', 'ACTIVE', 1, '{admin}');
         INSERT INTO access_role_versions (org_id, role_id, version, name_ko, status, change_mode, created_by)
           VALUES ('{org}', '{role}', 1, 'Role {role}', 'ACTIVE', 'SETUP', '{admin}');
         INSERT INTO access_role_lines (org_id, role_id, version, domain, levels)
           VALUES ('{org}', '{role}', 1, 'attendance', ARRAY['{level}']);
         INSERT INTO access_grants (org_id, account_id, role_id, scope_kind, workplace_id, valid_from,
             effective_in_setup, change_mode, reason_code, granted_by)
           VALUES ('{org}', '{id}', '{role}', {scope}, now() + interval '{starts} days', true, 'SETUP', 'TEST', '{admin}')",
    ))
    .await;
    id
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_colleague_takes_the_own_row_over_only_where_their_right_reaches_it(owner: PgPool) {
    let w = clerk(owner).await;
    let [here, elsewhere] = w.workplaces;
    // A right that starts tomorrow records nothing today.
    for (level, workplace, starts, reaches) in [
        ("view", None, -1, false),
        ("approve", None, -1, false),
        ("edit", Some(elsewhere), -1, false),
        ("edit", None, 1, false),
        ("edit", Some(here), -1, true),
        ("edit", None, -1, true),
    ] {
        let id = colleague(&w, level, workplace, starts).await;
        assert_eq!(
            told(&w).await,
            [(reaches, !reaches); 2],
            "{level} {workplace:?}"
        );
        let cells = PreviewInput {
            cells: vec![cell(&w, 1, TUE, "9-18")],
        };
        let preview = w.store.preview_entries(&w.hr(), cells).await.unwrap();
        assert_eq!(preview.refused, i64::from(reaches), "{level} {workplace:?}");
        let off = format!("UPDATE users SET is_active = false WHERE id = '{id}'");
        seed(&w.owner, off).await;
    }
    // An account outlives the employment of its person, who records nothing any more.
    let id = colleague(&w, "edit", None, -1).await;
    let left = format!(
        "UPDATE users SET employee_id = '{one}' WHERE id = '{id}';
         UPDATE employees SET employment_status = 'EXITED', exit_on = '2026-12-01' WHERE id = '{one}'",
        one = w.people[0]
    );
    seed(&w.owner, left).await;
    assert_eq!(told(&w).await, [(false, true); 2]);
}

// SPDX-License-Identifier: LicenseRef-Proprietary
//! A record saved on a day that was clocked past it after a close: where the clock events were on
//! screen the save decides the day, else the day stays marked.
use console_attendance_application::records::{CellInput, CorrectInput, KeepDay, PreviewInput};
use console_attendance_application::records_read::DayRead;
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};

use super::after_close::{MONDAY, later};
use super::closed_month::unlock;
use super::kept_records::{day, left_late};
use super::own_month::{linked, record, unlink_hr};
use super::own_uncounted::clocks;
use super::save::{cell, paper};
use super::support::{World, key};

/// Whether the day waits, whether its record was kept, and the minutes that stay out either way.
fn state(day: &DayRead) -> (bool, bool, Option<u32>) {
    let waits = day.clock_difference.map(|late| late.left_out_minutes);
    let kept = day.kept.as_ref().map(|kept| kept.left_out_minutes);
    (waits.is_some(), kept.is_some(), waits.or(kept).flatten())
}

async fn correct(w: &World, seen: KeepDay, value: &str, on_screen: bool) {
    let input = CorrectInput {
        value: value.into(),
        long_span_confirmed: true,
        reason: "left later".into(),
        evidence: paper(),
        hours: None,
        approves_minutes: 0,
        clocked_at: on_screen.then_some(seen.clocked_at),
    };
    let (hr, key) = (w.hr(), key());
    let saved = w.store.correct_entry(&hr, &key, seen.entry_id, input);
    saved.await.unwrap();
}

async fn seen(w: &World, date: time::Date) -> KeepDay {
    let day = day(w, date).await;
    KeepDay {
        entry_id: day.entry.unwrap().id,
        clocked_at: day.clock_difference.unwrap().clocked_at,
    }
}

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn a_save_decides_the_day_only_where_its_clock_events_were_on_screen(owner: PgPool) {
    let (w, _) = linked(owner).await;
    unlink_hr(&w).await;
    let lock = left_late(&w).await;
    unlock(&w, lock, OffsetDateTime::now_utc() + Duration::hours(1)).await;
    // The person left at 21:00.
    let monday = seen(&w, MONDAY).await;
    for (value, on_screen, expected) in [
        ("9-19", false, (true, false, Some(120))),
        ("9-20", true, (false, true, Some(60))),
        ("9-21", true, (false, false, None)),
        ("9-20", false, (true, false, Some(60))),
    ] {
        let now = day(&w, MONDAY).await.entry.unwrap().id;
        let seen = KeepDay {
            entry_id: now,
            ..monday
        };
        correct(&w, seen, value, on_screen).await;
        let day = day(&w, MONDAY).await;
        assert_eq!(state(&day), expected, "{value}, on screen: {on_screen}");
    }

    // Clocked again since the form was opened: the save is taken, and the day waits.
    let tuesday = seen(&w, later(1)).await;
    clocks(&w, 0, later(1), &[("CLOCK_IN", 1290), ("CLOCK_OUT", 1320)]).await;
    correct(&w, tuesday, "9-21", true).await;
    assert_eq!(state(&day(&w, later(1)).await), (true, false, Some(30)));
    let decisions = sqlx::query_scalar("SELECT count(*) FROM attendance_kept_records");
    let decisions: i64 = decisions.fetch_one(&w.owner).await.unwrap();
    assert_eq!(
        decisions, 1,
        "only Monday's 9-20 left something out knowingly"
    );

    // The first record of a day is a decision like a correction, and its preview says what it leaves out.
    let wednesday = later(2);
    clocks(&w, 0, wednesday, &[("CLOCK_IN", 540), ("CLOCK_OUT", 1260)]).await;
    let clocked_at = day(&w, wednesday)
        .await
        .clock_difference
        .unwrap()
        .clocked_at;
    let typed = |clocked_at| CellInput {
        clocked_at,
        ..cell(&w, 0, wednesday, "=")
    };
    for (clocked_at, left_out) in [(None, None), (Some(clocked_at), Some(180))] {
        let cells = vec![typed(clocked_at)];
        let preview = w
            .store
            .preview_entries(&w.hr(), PreviewInput { cells })
            .await;
        let after = preview.unwrap().cells.remove(0).after.unwrap();
        assert_eq!(
            after.clock_difference.and_then(|l| l.left_out_minutes),
            left_out
        );
    }
    record(&w, vec![typed(Some(clocked_at))]).await;
    assert_eq!(state(&day(&w, wednesday).await), (false, true, Some(180)));
}

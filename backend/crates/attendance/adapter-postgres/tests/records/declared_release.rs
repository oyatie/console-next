// SPDX-License-Identifier: LicenseRef-Proprietary
//! Until hours entry is released, the server refuses hours on every write path, typed or
//! by field, and no day is ever recorded as hours.

use console_attendance_application::records::{CorrectInput, PreviewInput};
use sqlx::PgPool;

use super::closed_month::cells_refused;
use super::declared::{TUE, day, hours};
use super::save::{cell, paper, save, scheduled};
use super::support::key;
use super::typed_buckets::by_field;

#[sqlx::test(migrator = "console_platform_test_support::MIGRATOR")]
async fn every_write_refuses_hours_until_released(owner: PgPool) {
    let w = scheduled(owner).await;
    let ten = hours(480, 120, 0, 0);
    let preview = w
        .store
        .preview_entries(
            &w.hr(),
            PreviewInput {
                cells: vec![by_field(&w, 0, TUE, ten)],
            },
        )
        .await
        .unwrap();
    assert_eq!(preview.cells[0].code, Some("hours_without_times"));
    for (typed, code) in [
        (cell(&w, 0, TUE, "8h+2"), "overtime_typed"),
        (by_field(&w, 0, TUE, ten), "hours_without_times"),
    ] {
        let refused = w
            .store
            .save_entries(&w.hr(), &key(), save(vec![typed]))
            .await;
        assert_eq!(cells_refused(refused), [code]);
    }
    // A day recorded in clock times is not corrected into hours either.
    w.store
        .save_entries(&w.hr(), &key(), save(vec![cell(&w, 0, TUE, "9-18")]))
        .await
        .unwrap();
    let entry = day(&w, 0, TUE).await.3;
    let fix = |value: &str, hours| CorrectInput {
        value: value.into(),
        long_span_confirmed: false,
        reason: "Checked against the paper sheet".into(),
        evidence: paper(),
        hours,
        approves_minutes: 0,
        clocked_at: None,
    };
    for (correction, code) in [
        (fix("8h+2", None), "overtime_typed"),
        (fix("", Some(ten)), "hours_without_times"),
    ] {
        let refused = w
            .store
            .correct_entry(&w.hr(), &key(), entry, correction)
            .await;
        assert_eq!(cells_refused(refused), [code]);
    }
    let declared: i64 =
        sqlx::query_scalar("SELECT count(*) FROM attendance_entries WHERE kind = 'DECLARED'")
            .fetch_one(&w.owner)
            .await
            .unwrap();
    assert_eq!(declared, 0);
}

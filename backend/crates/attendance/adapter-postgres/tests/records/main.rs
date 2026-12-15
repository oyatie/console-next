#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
//! Attendance records (ATT S2) against Postgres with RLS, one test binary.

mod close_marks;
mod closed_month;
mod closed_month_db_guard;
mod closed_month_order;
mod conflict;
mod decision_reads;
mod detail;
mod edits;
mod evidence;
mod grammar;
mod issues;
mod long_spans;
mod month_grid_summary;
mod off_work_days;
mod overtime;
mod overtime_holds;
mod overtime_source;
mod punch_import;
mod recognition_reads;
mod save;
mod scheduled_leave;
mod security;
mod security_support;
#[path = "../schedule/support.rs"]
mod support;
mod thresholds;
mod unscheduled;

mod week52;

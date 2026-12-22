#![allow(clippy::expect_used, clippy::unwrap_used, clippy::panic)]
//! Attendance records (ATT S2) against Postgres with RLS, one test binary.

mod close_marks;
mod close_snapshot;
mod close_snapshot_race;
mod closed_month;
mod closed_month_db_guard;
mod closed_month_decisions;
mod closed_month_order;
mod closed_month_plans;
mod conflict;
mod decision_reads;
mod declared;
mod declared_approvals;
mod declared_holds;
mod declared_release;
mod declared_shown;
mod department;
mod department_schedule;
mod detail;
mod edits;
mod evidence;
mod filled_break;
mod grammar;
mod issues;
mod long_spans;
mod month_grid_summary;
mod off_work_days;
mod overtime;
mod overtime_holds;
mod overtime_source;
mod punch_import;
mod reach;
mod recognition_reads;
mod recognition_rule;
mod save;
mod scheduled_leave;
mod security;
mod security_support;
#[path = "../schedule/support.rs"]
mod support;
mod thresholds;
mod typed_buckets;
mod unscheduled;
mod week52;
mod week52_overtime;
mod weekly_entry;

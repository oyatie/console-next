// SPDX-License-Identifier: LicenseRef-Proprietary
//! Every path the attendance router mounts, listed for the configured route surface.

use super::*;

pub const ATTENDANCE_ME_EXCEPTIONS_PATH: &str = "/api/v1/attendance/me/exceptions";
pub const ATTENDANCE_ME_WEEK52_PATH: &str = "/api/v1/attendance/me/week52";
pub const ATTENDANCE_ME_MONTH_PATH: &str = "/api/v1/attendance/me/month";

pub const ATTENDANCE_ROUTE_PATHS: &[&str] = &[
    ATTENDANCE_EXCEPTIONS_PATH,
    ATTENDANCE_EXCEPTION_DETAIL_PATH,
    ATTENDANCE_EXCEPTION_RESOLVE_PATH,
    ATTENDANCE_SUBSTITUTIONS_PATH,
    ATTENDANCE_SUBSTITUTION_CANDIDATES_PATH,
    ATTENDANCE_SUBSTITUTION_CANCEL_PATH,
    ATTENDANCE_CLOSES_PATH,
    ATTENDANCE_CLOSE_PREFLIGHT_PATH,
    ATTENDANCE_CLOSE_AMEND_PATH,
    ATTENDANCE_WEEK52_PATH,
    ATTENDANCE_WEEK52_ACK_PATH,
    ATTENDANCE_ME_EXCEPTIONS_PATH,
    ATTENDANCE_ME_WEEK52_PATH,
    ATTENDANCE_ME_MONTH_PATH,
    schedule::PATTERNS_PATH,
    schedule::PATTERN_RETIRE_PATH,
    schedule::TREE_PATH,
    schedule::CALENDAR_PATH,
    schedule::LAYERS_PATH,
    schedule::LAYERS_PREVIEW_PATH,
    schedule::LAYER_CANCEL_PATH,
    schedule::CREWS_PATH,
    schedule::CREW_MEMBERS_PATH,
    schedule::HOLIDAYS_PATH,
    schedule::HOLIDAYS_PREVIEW_PATH,
    schedule::HOLIDAY_RETIRE_PATH,
    schedule::ME_SCHEDULE_PATH,
    overtime::PATH,
    overtime::DECLARED_PATH,
    overtime::DAYS_PATH,
    records::DAYS_PATH,
    records::MONTH_PATH,
    records::PERSON_MONTH_PATH,
    records::ENTRIES_KEEP_PATH,
    records::ENTRIES_PREVIEW_PATH,
    records::ENTRIES_PATH,
    records::BATCH_UNDO_PATH,
    punch_import::BATCH_IMPORT_PATH,
    records::ENTRY_CORRECT_PATH,
    records::ENTRY_VOID_PATH,
];

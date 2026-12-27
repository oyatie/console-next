// SPDX-License-Identifier: LicenseRef-Proprietary
export const enAttendanceClose = {
  "attendanceClose.check.open_exceptions": "{count, plural, =0 {No unreviewed exceptions} other {Unreviewed exceptions: {count, number}}}",
  "attendanceClose.check.pending_leave": "{count, plural, =0 {No leave awaiting approval} other {Leave awaiting approval: {count, number}}}",
  "attendanceClose.check.not_already_closed": "First close of this month",
  "attendanceClose.check.already_closed": "This month is already closed",
  "attendanceClose.check.blocking_marks": "No blocking marks in the month timesheet",
  "attendanceClose.check.mark": "{mark} in the month timesheet: {count, plural, one {# person-day} other {# person-days}}",
  "attendanceClose.refused": "This month cannot close yet: {checks}.",
  "attendanceClose.detail.open_exceptions": "{count, plural, =0 {Every exception this month has been reviewed} other {Review them under Needs review before closing}}",
  "attendanceClose.detail.pending_leave": "{count, plural, =0 {No leave request is waiting for a decision} other {Waiting for a leave decision; does not hold the close}}",
  "attendanceClose.detail.not_already_closed": "No close has been recorded for this month yet",
  "attendanceClose.detail.already_closed": "To change a closed month, request a period unlock",
  "attendanceClose.detail.blocking_marks": "Every work day in the month timesheet is scheduled and recorded",
  "attendanceClose.detail.mark.NO_SCHEDULE": "Days with no work schedule; assign one under Work schedules",
  "attendanceClose.detail.mark.NO_RECORD": "Past work days with nothing recorded; enter them under Attendance records",
  "attendanceClose.detail.mark.MISSING_OUT": "Days with a clock-in and no clock-out; enter the clock-out under Attendance records",
  "attendanceClose.askLocks": "Ask a period lock manager",
} as const;

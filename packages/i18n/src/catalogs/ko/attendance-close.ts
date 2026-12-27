// SPDX-License-Identifier: LicenseRef-Proprietary
import type { enAttendanceClose } from "../en/attendance-close";
export const koAttendanceClose: Record<keyof typeof enAttendanceClose, string> = {
  "attendanceClose.check.open_exceptions": "{count, plural, =0 {미확인 예외 없음} other {미확인 예외 {count, number}건}}",
  "attendanceClose.check.pending_leave": "{count, plural, =0 {휴가 승인 대기 없음} other {휴가 승인 대기 {count, number}건}}",
  "attendanceClose.check.not_already_closed": "이 달 첫 마감",
  "attendanceClose.check.already_closed": "이미 마감한 달",
  "attendanceClose.check.blocking_marks": "월간 근무표에 마감을 막는 표시 없음",
  "attendanceClose.check.mark": "월간 근무표 {mark} {count, number}건",
  "attendanceClose.check.before_start": "시작 전 기록 없는 날 {count, number}건",
  "attendanceClose.beforeStart.people": "{names} 외 {more, number}명",
  "attendanceClose.beforeStart.days": "{range} 중 {days, number}일",
  "attendanceClose.beforeStart.rest": "외 {more, number}명",
  "attendanceClose.refused": "아직 이 달을 마감할 수 없습니다: {checks}.",
  "attendanceClose.detail.open_exceptions": "{count, plural, =0 {이 달 예외를 모두 확인했습니다} other {확인 필요에서 먼저 확인해야 마감할 수 있습니다}}",
  "attendanceClose.detail.pending_leave": "{count, plural, =0 {결정을 기다리는 휴가 신청이 없습니다} other {휴가 결정 대기 중 · 마감을 막지 않음}}",
  "attendanceClose.detail.not_already_closed": "이 달은 아직 마감한 기록이 없습니다",
  "attendanceClose.detail.already_closed": "마감한 달의 변경은 정정 기록으로 남깁니다",
  "attendanceClose.detail.blocking_marks": "시작한 날부터 모든 근무일에 근무 일정과 기록이 있습니다",
  "attendanceClose.detail.before_start": "운영 시작과 첫 기록보다 이른 날입니다 · 마감을 막지 않음",
  "attendanceClose.detail.mark.NO_SCHEDULE": "근무 일정이 없는 날입니다 · 근무 일정에서 지정합니다",
  "attendanceClose.detail.mark.NO_RECORD": "기록이 없는 지난 근무일입니다 · 근태 기록에서 입력합니다",
  "attendanceClose.detail.mark.MISSING_OUT": "출근만 있고 퇴근 기록이 없는 날입니다 · 근태 기록에서 퇴근을 입력합니다",
};

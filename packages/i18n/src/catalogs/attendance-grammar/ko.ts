// SPDX-License-Identifier: LicenseRef-Proprietary
import type { enAttendanceGrammar } from "./en";

export const koAttendanceGrammar: Record<keyof typeof enAttendanceGrammar, string> = {
  "attendanceRecords.grammar.label": "근태 기록 입력 방법",
  "attendanceRecords.grammar.hint": "9-18 · 9:30-18:15 · 22-6+ (다음 날 퇴근) · 9-18 휴1 (휴게 1시간) · 9-18 휴0 (휴게 없이 근무) · 9-15,16-18 (외출) · 7:52- (출근만) · = (소정대로) · x (결근) · o (외근) · 출장",
  "attendanceRecords.grammar.hoursHint": "출퇴근 시각 없이 시간으로: 8h · 8시간 30분 · 8+2 (연장 2시간) · +2 (소정에 2시간 더) · 8h 휴일 (휴일근로) · 8h 야간 2h (그중 야간 2시간)",
  "attendanceRecords.refusal.break_in_minutes": "휴게는 분으로 입력합니다 (60 = 1시간) · 시간으로는 휴1",
  "attendanceRecords.refusal.break_outside_times": "휴게는 출근과 퇴근 시각 사이에 있어야 합니다",
  "attendanceRecords.refusal.entry_too_long": "80자까지 입력할 수 있습니다",
};

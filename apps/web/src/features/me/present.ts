// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { codeText } from "../../lib/code-text";
import { ATTENDANCE_MARK, halfLeaveText, labeled } from "../../lib/labels";
import { compactHours, isRestDay, type OwnDay, type OwnEntry } from "./domain/own-month";

const pad = (n: number) => String(n).padStart(2, "0");
/** Minutes of a work date as a clock: "17:00", and "06:00 (+1)" for the next day's. */
export const clockText = (min: number) => {
  const time = `${pad(Math.floor((min % 1440) / 60))}:${pad(min % 60)}`;
  return min >= 1440 ? t("attendancePatterns.clock.next", { time }) : time;
};

export const spanText = (start: number, end: number) => t("attendancePatterns.shift.span", { start: clockText(start), end: clockText(end) });

const offWorkText = (code: string) => codeText(`attendanceRecords.offWork.${code}`, code);

/** What was scheduled: leave, the shift with any half of it on leave, or the day off by its name. */
export function planText({ plan, off_work, half_leave = [] }: OwnDay): string {
  if (off_work) return offWorkText(off_work);
  const shift = plan.shift && spanText(plan.shift.start, plan.shift.end);
  if (plan.kind === "WORK" && shift) return [...half_leave.map(halfLeaveText), shift].join(" · ");
  if (plan.holiday_work && shift) return `${t("me.attendance.desk.key.holidayWork")} ${shift}`;
  return plan.holiday_name ?? t(`attendance.dayKind.${plan.kind}`);
}

/** What was recorded: clock times, hours without them, or the kind of day. */
export function entryText({ kind, segments, declared }: OwnEntry): string {
  if (kind === "TIMES") return segments.map(w => spanText(w.start, w.end)).join(", ");
  if (kind === "CLOCK_IN_ONLY") return t("attendanceRecords.entry.inOnly", { time: clockText(segments[0]?.start ?? 0) });
  if (kind === "DECLARED" && declared) {
    const { break: _b, late: _l, early: _e, away: _a, ...worked } = declared;
    return t("attendanceRecords.entry.declared", { hours: fmtMinutes(Object.values(worked).reduce((n, m) => n + m, 0)) });
  }
  return codeText(`attendanceRecords.entry.${kind}`, kind);
}

/** How many days of a week are in none of its sums yet, if any. */
export const uncountedText = (week: { uncounted_days?: number } | undefined) =>
  week?.uncounted_days ? t("me.attendance.desk.uncounted", { count: week.uncounted_days }) : undefined;

/** A day's state (`dayState`) in words. */
export function stateText(state: string): string {
  if (state === "WORKING") return t("me.attendance.recordState.CLOCKED_IN");
  if (state === "DONE") return t("me.attendance.recordState.OFF_DUTY");
  if (state === "PLANNED" || state === "UNCOUNTED" || state === "AFTER_CLOSE" || state === "KEPT") return t(`me.attendance.desk.state.${state}`);
  if (state === "ANNUAL_LEAVE" || state === "LEAVE_OF_ABSENCE") return offWorkText(state);
  const mark = labeled(ATTENDANCE_MARK, state);
  return mark.label === state ? codeText(`attendanceRecords.entry.${state}`, state) : mark.label;
}

/** The clocked time that the record HR kept leaves out, where it is known. */
export const leftOutText = ({ kept }: OwnDay) =>
  kept?.left_out_minutes ? t("attendanceClose.keep.leftOut", { time: fmtMinutes(kept.left_out_minutes) }) : undefined;

/** A clock time that came after a day's record: the times of the day itself are the record's. */
export function clockedText({ entry, clock }: OwnDay, at: "in_minutes" | "out_minutes"): string | undefined {
  const minutes = entry && clock?.[at];
  return minutes === undefined ? undefined : t("me.attendance.desk.week.clocked", { time: clockText(minutes) });
}

export type OvertimeMark = { tone: "unapproved" | "refused" | "overtime" | "holiday"; text: string; word: string; minutes: number };

/** A day's overtime and holiday work with what was decided, what still needs a decision first. */
export function overtimeOf(day: OwnDay, refused: number): OvertimeMark[] {
  const waiting = day.waiting_minutes;
  const approved = day.approved_minutes + day.planned_overtime_minutes;
  const restDay = isRestDay(day);
  const marks: OvertimeMark[] = [];
  if (waiting > 0) marks.push({ tone: "unapproved", text: `+${compactHours(waiting)}`, word: t("me.attendance.desk.status.WAITING"), minutes: waiting });
  if (refused > 0) marks.push({ tone: "refused", text: compactHours(refused), word: t("me.attendance.desk.status.REJECTED"), minutes: refused });
  if (approved > 0) {
    marks.push({
      tone: restDay ? "holiday" : "overtime",
      text: restDay ? t("attendance.monthConsole.grid.badge.holidayWork") : `+${compactHours(approved)}`,
      word: t("me.attendance.desk.status.APPROVED"),
      minutes: approved,
    });
  }
  return marks;
}

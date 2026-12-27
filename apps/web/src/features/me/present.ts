// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import { codeText } from "../../lib/code-text";
import { ATTENDANCE_MARK, halfLeaveText, labeled } from "../../lib/labels";
import { compactHours, isRestDay, type OwnDay, type OwnEntry } from "./domain/own-month";

const pad = (n: number) => String(n).padStart(2, "0");
const timeText = (min: number) => `${pad(Math.floor((min % 1440) / 60))}:${pad(min % 60)}`;
/** Minutes of a work date as a clock: "17:00", and "06:00 (+1)" for the next day's. */
export const clockText = (min: number) => (min >= 1440 ? t("attendancePatterns.clock.next", { time: timeText(min) }) : timeText(min));

export const spanText = (start: number, end: number) => t("attendancePatterns.shift.span", { start: clockText(start), end: clockText(end) });

/** The same without the "(+1)", for a narrow column: "23:00–07:00". An end not there yet stays open. */
export const shortSpanText = (start: number, end?: number) => t("attendancePatterns.shift.span", { start: timeText(start), end: end === undefined ? "" : timeText(end) });

const offWorkText = (code: string) => codeText(`attendanceRecords.offWork.${code}`, code);

/** What was scheduled: leave, the shift with any half of it on leave, the day off by its name, or that nobody has planned it yet. */
export function planText({ plan, off_work, half_leave = [] }: OwnDay, span: (start: number, end: number) => string = spanText): string {
  if (off_work) return offWorkText(off_work);
  if (plan.kind === "NO_SCHEDULE") return t("me.attendance.plan.open");
  const shift = plan.shift && span(plan.shift.start, plan.shift.end);
  if (plan.kind === "WORK" && shift) return [...half_leave.map(halfLeaveText), shift].join(" · ");
  if (plan.holiday_work && shift) return `${t("me.attendance.desk.key.holidayWork")} ${shift}`;
  return plan.holiday_name ?? t(`attendance.dayKind.${plan.kind}`);
}

/** What was recorded: clock times, hours without them, or the kind of day. */
export function entryText({ kind, segments, declared, break_minutes, break_added }: OwnEntry): string {
  if (kind === "TIMES") {
    const value = segments.map(w => spanText(w.start, w.end)).join(", ");
    return break_minutes === undefined ? value : t(break_added ? "attendance.hours.entry.withAddedBreak" : "attendance.hours.entry.withBreak", { value, break: fmtMinutes(break_minutes) });
  }
  if (kind === "CLOCK_IN_ONLY") return t("attendanceRecords.entry.inOnly", { time: clockText(segments[0]?.start ?? 0) });
  if (kind === "DECLARED" && declared) {
    const { break: _b, late: _l, early: _e, away: _a, ...worked } = declared;
    return t("attendanceRecords.entry.declared", { hours: fmtMinutes(Object.values(worked).reduce((n, m) => n + m, 0)) });
  }
  return codeText(`attendanceRecords.entry.${kind}`, kind);
}

/** When the person was at work, in a narrow column: the recorded stretches, else the clock's. Hours without times have none. */
export function workedText({ entry, clock }: OwnDay): string {
  if (entry?.kind === "TIMES") return entry.segments.map(w => shortSpanText(w.start, w.end)).join(", ");
  if (entry?.kind === "CLOCK_IN_ONLY") return shortSpanText(entry.segments[0]?.start ?? 0);
  if (entry) return entry.kind === "DECLARED" ? "" : entryText(entry);
  return clock?.in_minutes === undefined ? "" : shortSpanText(clock.in_minutes, clock.out_minutes);
}

/** How many days of a week are in none of its sums yet, if any. */
export const uncountedText = (week: { uncounted_days?: number } | undefined) =>
  week?.uncounted_days ? t("me.attendance.desk.uncounted", { count: week.uncounted_days }) : undefined;

/** A day's state (`dayState`) in words. */
export function stateText(state: string): string {
  if (state === "WORKING") return t("me.attendance.recordState.CLOCKED_IN");
  if (state === "DONE") return t("me.attendance.recordState.OFF_DUTY");
  if (state === "PLANNED" || state === "UNCOUNTED") return t(`me.attendance.desk.state.${state}`);
  if (state === "ANNUAL_LEAVE" || state === "LEAVE_OF_ABSENCE") return offWorkText(state);
  const mark = labeled(ATTENDANCE_MARK, state);
  return mark.label === state ? codeText(`attendanceRecords.entry.${state}`, state) : mark.label;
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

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

type Shift = NonNullable<OwnDay["plan"]["shift"]>;
/** Each break of a shift. It lasts a day at most, so no break needs the next-day mark. */
const breakTexts = ({ breaks }: Shift) => breaks.map(b => `${t("attendanceOverview.interval.BREAK")} ${t("attendancePatterns.shift.span", { start: timeText(b.start), end: timeText(b.end) })}`);
/** A shift's hours, then each break. */
export const shiftParts = (shift: Shift) => [spanText(shift.start, shift.end), ...breakTexts(shift)];

const offWorkText = (code: string) => codeText(`attendanceRecords.offWork.${code}`, code);

/** What was scheduled: leave, the shift with any half of it on leave, or the day off by its name. */
export function planText({ plan, off_work, half_leave = [] }: OwnDay): string {
  if (off_work) return offWorkText(off_work);
  const shift = plan.shift && spanText(plan.shift.start, plan.shift.end);
  if (plan.kind === "WORK" && shift) return [...half_leave.map(halfLeaveText), shift].join(" · ");
  if (plan.holiday_work && shift) return `${t("me.attendance.desk.key.holidayWork")} ${shift}`;
  return plan.holiday_name ?? t(`attendance.dayKind.${plan.kind}`);
}

/** What was scheduled, then each break of the shift where one is worked. */
export const planParts = (day: OwnDay) =>
  [planText(day), ...(day.plan.shift && !day.off_work && (day.plan.kind === "WORK" || day.plan.holiday_work) ? breakTexts(day.plan.shift) : [])];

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
  if (state === "PLANNED" || state === "UNCOUNTED" || state === "WITH_HR" || state === "KEPT") return t(`me.attendance.desk.state.${state}`);
  if (state === "ANNUAL_LEAVE" || state === "LEAVE_OF_ABSENCE") return offWorkText(state);
  const mark = labeled(ATTENDANCE_MARK, state);
  return mark.label === state ? codeText(`attendanceRecords.entry.${state}`, state) : mark.label;
}

/** The clocked time that a record leaves out which HR kept, or which stands without a decision, where it is known. */
export function leftOutText({ kept, left_out_minutes }: OwnDay) {
  const minutes = kept?.left_out_minutes ?? left_out_minutes;
  return minutes ? t("attendanceClose.keep.leftOut", { time: fmtMinutes(minutes) }) : undefined;
}

type TimeOf = "in_minutes" | "out_minutes";

/** The clock time that a day's record holds, if it holds one. */
function recordedTime({ entry }: OwnDay, at: TimeOf): number | undefined {
  if (at === "in_minutes") return entry?.kind === "TIMES" || entry?.kind === "CLOCK_IN_ONLY" ? entry.segments[0]?.start : undefined;
  return entry?.kind === "TIMES" ? entry.segments.at(-1)?.end : undefined;
}

/** A clock time beside a day's record that is not the record's own. */
export function clockedText(day: OwnDay, at: TimeOf): string | undefined {
  const minutes = day.entry && day.clock?.[at];
  return minutes === undefined || minutes === recordedTime(day, at) ? undefined : t("me.attendance.desk.week.clocked", { time: clockText(minutes) });
}

/** A day's time in the week: the record's with what was clocked instead below it, or the clock's alone. */
export function weekTimes(day: OwnDay, at: TimeOf): [string, string?] {
  const recorded = recordedTime(day, at);
  const minutes = recorded ?? day.clock?.[at];
  if (minutes === undefined) return ["—"];
  const below = recorded === undefined ? undefined : clockedText(day, at);
  return below ? [clockText(minutes), below] : [clockText(minutes)];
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

// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { isMessageId, t } from "@console/i18n";
import { useReleaseToggle } from "../../lib/release-toggles";
import { fmtDate, fmtDateTime, fmtMinutes, fmtMonth, fmtWeekday } from "@console/i18n/format";
import { commitLabel } from "../../ui/composer/actions";
import { clock, duration, nextDay, signedDuration, workMinutes, type Shift } from "./domain/minutes";
import type { Skipped } from "./domain/grid";
import type { ClockDifferenceFilter } from "./domain/month-console-summary";
import type { PageState } from "./domain/month-state";
import type { DaySpec } from "./domain/pattern";
import { closeBlockedOf, type AttendancePlannedVsActual, type BoardRow, type ClosePreflight, type ContractualHoliday, type DayBoard, type DeclaredHours, type Entry, type Pattern, type Week52Row } from "./api";
import { declaredText, markTone } from "./domain/day";
import { BUCKETS, totals, typedHours, type BucketKey } from "./domain/buckets";

type BoardGroup = Pick<DayBoard["groups"][number], "people" | "normal" | "no_schedule" | "marks" | "rest" | "on_leave">;
/** How many people on a leave of absence were set apart from a head count; nothing when none were. */
export const onLeaveNote = (count: number | undefined) => (count ? t("attendanceRecords.ledger.onLeave", { count }) : null);
/** A day board group's line, then its days off and the people set apart, as the board draws them; a group of people all on leave shows only that note. */
export const boardGroupMeta = (g: BoardGroup) => [
  g.people > 0 ? t("attendanceRecords.board.groupMeta", { people: g.people, normal: g.normal, unscheduled: g.no_schedule, blocking: g.marks.blocking, decision: g.marks.decision }) : null,
  g.rest ? t("attendanceRecords.board.rest", { count: g.rest }) : null,
  onLeaveNote(g.on_leave),
].filter(Boolean).join(" · ");
/** The day board's head count label, with people on a leave of absence set apart. */
export const subjectsLabel = (scope: string, onLeave: number | undefined) => [scope, onLeaveNote(onLeave)].filter(Boolean).join(" · ");

/** A grid row's mark totals retain their domain categories while tones come from the registry. */
export function toneCounts(marks: readonly string[], declared = false) {
  const n = { blocking: 0, decision: 0, info: 0 };
  for (const mark of marks) {
    const tone = markTone(mark, declared);
    if (tone === "danger") n.blocking += 1;
    else if (tone === "warn") n.decision += 1;
    else if (tone === "info") n.info += 1;
  }
  return n;
}

/** A month label with its year. */
export const monthText = (d: string) => fmtMonth(d);
/** A full business date. */
export const dayText = (d: string) => fmtDate(d);
/** A weekday label for the attendance calendar. */
export const weekdayText = (d: string) => fmtWeekday(d);
export const dateText = (d: string) => fmtDate(d, { weekday: "short" });

/** What the day sheet is doing to one person-day: reading it, recording it, correcting it, voiding it, or entering its hours as work lines. */
export type DayDockMode = "view" | "record" | "correct" | "void" | "hours";

/** The record pane head of a person-day in each mode: its title (also the pane's name) and whose day it is. */
export function dayPaneHead(mode: DayDockMode, date: string, person?: { name: string; employee_number?: string | null }) {
  const title = mode === "record" ? commitLabel({ kind: "attendanceHours", mode: "record" }) : mode === "correct" ? t("attendanceRecords.correct.title") : mode === "void" ? t("attendanceRecords.void.title") : mode === "hours" ? t("attendance.hours.title") : t("attendanceRecords.day.title", { date: dateText(date) });
  return { label: title, title, meta: person && (mode === "view" ? `${person.name} ${person.employee_number ?? ""}`.trim() : `${person.name} · ${dateText(date)}`) };
}

/** A clock with the next-day mark: "06:00 (+1)". */
export const clockText = (min: number) => (nextDay(min) ? t("attendancePatterns.clock.next", { time: clock(min) }) : clock(min));

type Clock = { in_minutes?: number; out_minutes?: number; clocked_minutes?: number };
/** Clock times no record has taken in: "08:00–21:00 · 13 hours incl. breaks", or the one that is there. */
export function clockedText({ in_minutes: from, out_minutes: to, clocked_minutes: clocked }: Clock): string {
  const alone = (kind: "CLOCK_IN" | "CLOCK_OUT", at: number) => `${t(`me.attendance.recordKind.${kind}`)} ${clockText(at)}`;
  const times = from !== undefined && to !== undefined ? t("attendancePatterns.shift.span", { start: clockText(from), end: clockText(to) })
    : from !== undefined ? alone("CLOCK_IN", from)
    : to !== undefined ? alone("CLOCK_OUT", to)
    : "";
  return [times, clocked && t("attendance.overtime.inclBreaks", { time: fmtMinutes(clocked) })].filter(Boolean).join(" · ");
}

/** What a week's figures leave out: the days not counted yet, and the hours clocked on them. */
export const weekUncounted = ({ uncounted = [], clocked_minutes: clocked = 0 }: Week52Row) =>
  [uncounted.length > 0 && t("me.attendance.desk.uncounted", { count: uncounted.length }), clocked > 0 && t("attendance.overtime.inclBreaks", { time: fmtMinutes(clocked) })].filter(Boolean).join(" · ");

/** "09:00–18:00": a shift's hours, its breaks unsaid. */
export const spanText = ({ start, end }: { start: number; end: number }) => t("attendancePatterns.shift.span", { start: clockText(start), end: clockText(end) });

/** "Break 12:00–13:00" for each break. A shift lasts a day at most, so no break needs the next-day mark. */
export const breakTexts = ({ breaks }: Shift) => breaks.map(({ start, end }) => `${t("attendanceOverview.interval.BREAK")} ${t("attendancePatterns.shift.span", { start: clock(start), end: clock(end) })}`);

/** "08:00–17:00 · break 1:00": the window, then its breaks as a duration. */
export function shiftText(s: Shift): string {
  const rest = s.end - s.start - workMinutes(s);
  const span = spanText(s);
  return rest ? t("attendancePatterns.shift.withBreak", { span, rest: duration(rest) }) : span;
}

/** What a day of a pattern is, in words: the shift, or weekly rest day / day off. */
export const daySpecText = (d: DaySpec) => (d.kind === "WORK" && d.shift ? shiftText(d.shift) : t(`attendance.dayKind.${d.kind}`));

/** A pattern's shape in one line: five days a week 08:00–17:00, a 6-day cycle with 4 work days, or the staggered starts. */
export function patternShape(p: Pick<Pattern, "kind" | "days" | "slots" | "start_choices" | "cycle_days">): string {
  const days = (p.kind === "ROTATION" ? p.slots?.map((s) => s.day) : p.days) ?? [];
  const working = days.filter((d) => d.kind === "WORK" && d.shift);
  const first = working[0]?.shift;
  if (p.kind === "ROTATION") return t("attendancePatterns.shape.rotation", { cycle: p.cycle_days, days: working.length });
  const span = first ? spanText(first) : "";
  if (p.kind === "STAGGERED") return t("attendancePatterns.shape.staggered", { starts: (p.start_choices ?? []).map(clock).join(" · "), days: working.length });
  return t("attendancePatterns.shape.weekly", { days: working.length, span });
}

/** Why days were left when a value was put on many at once, only the reasons there were. */
export const leftText = (skipped: Skipped) => Object.entries(skipped).map(([why, count]) => t("attendance.fill.left", { why, count })).join(", ");
/** What was put on many days at once, then why the others were left. */
export const withLeft = (done: string, skipped: Skipped) => {
  const reasons = leftText(skipped);
  return reasons ? t("attendance.fill.skipped", { done, reasons }) : done;
};
export const fillText = ({ filled, skipped }: { filled: number; skipped: Skipped }) => withLeft(t("attendanceRecords.fill.done", { filled }), skipped);

/** The words for a server refusal this screen knows, else undefined (the generic failure text follows). */
export const refusalText = (code: string) => {
  const id = [`attendance.refusal.${code}`, `attendanceRecords.refusal.${code}`, `attendanceClose.refusal.${code}`, `crud.refused.${code}`].find(isMessageId);
  return id ? t(id) : undefined;
};

type RowFound = { code: string; message: string; employee_number?: string; person?: { name: string; employee_number?: string | null } };
/** Why an imported row is held; a row whose number or name is somebody else's says who was found for it. */
export const heldRowText = ({ code, message, employee_number, person }: RowFound) =>
  !person ? refusalText(code) ?? message
    : code === "employee_name_mismatch" && employee_number ? t("attendance.import.numberOf", { name: person.name })
      : t("attendance.import.idOf", { name: [person.name, person.employee_number].filter(Boolean).join(" ") });

/** The hours a day has recorded; a clock-in stays open until the clock-out. */
export const recordedText = ({ kind, segments, declared }: Entry) =>
  kind === "CLOCK_IN_ONLY" ? `${clockText(segments[0]?.start ?? 0)}–` : kind === "TIMES" || kind === "DECLARED" ? entryText(kind, segments, declared) : undefined;

/** A saved entry in words: "07:52–17:04", "07:52 in", "8h+2 · no clock times", or its kind (absent …). */
export function entryText(kind: Entry["kind"], segments: readonly { start: number; end: number }[], declared?: DeclaredHours, breakMinutes?: number): string {
  if (kind === "TIMES") {
    const spans = segments.map(spanText).join(", ");
    return breakMinutes ? t("attendance.hours.entry.withBreak", { value: spans, break: duration(breakMinutes) }) : spans;
  }
  if (kind === "CLOCK_IN_ONLY") return t("attendanceRecords.entry.inOnly", { time: clockText(segments[0]?.start ?? 0) });
  if (kind === "DECLARED" && declared) {
    const sum = totals(declared);
    const words = [declaredText(declared)];
    if (sum.holiday) words.push(t("attendanceRecords.entry.declaredHoliday"));
    if (sum.night) words.push(t("attendanceRecords.entry.declaredNight", { hours: typedHours(sum.night) }));
    return t("attendanceRecords.entry.declared", { hours: words.join(" ") });
  }
  const id = `attendanceRecords.entry.${kind}`;
  return isMessageId(id) ? t(id) : kind;
}

const ADJUSTED = { SPLIT: "attendance.hours.adjusted.split", BREAK_ADDED: "attendance.hours.adjusted.break", REST_DAY_NOT_HOLIDAY: "attendance.hours.adjusted.restDay" } as const;

const ADJUSTED_SHOWN = 5;
/**
 * What the server changed or read differently in saved days, a sentence each naming the person (`nameOf`; unnamed when
 * the screen does not know them) and the day; past five sentences the rest are counted. A kind this console does not know
 * is left out.
 */
export function adjustedText(
  adjusted: readonly { employee_id: string; work_date: string; kind: string; minutes: number }[] | undefined,
  nameOf: (employeeId: string) => string | undefined,
): string[] {
  const all = (adjusted ?? []).flatMap((a) => {
    const id = ADJUSTED[a.kind as keyof typeof ADJUSTED];
    if (!id) return [];
    const name = nameOf(a.employee_id);
    const date = dateText(a.work_date);
    return [t(id, { date: name ? t("attendance.hours.adjusted.whose", { name, date }) : date, minutes: duration(a.minutes) })];
  });
  return all.length > ADJUSTED_SHOWN ? [...all.slice(0, ADJUSTED_SHOWN), t("attendance.hours.adjusted.more", { n: all.length - ADJUSTED_SHOWN })] : all;
}

/** A day's classified minutes, the buckets above zero: "Regular 8:00 · Holiday · overtime · night 2:00"; "" when none. */
export const bucketsText = (b: Partial<Record<BucketKey, number>>) =>
  BUCKETS.filter((k) => (b[k] ?? 0) > 0).map((k) => `${t(`attendance.hours.bucket.${k}`)} ${duration(b[k]!)}`).join(" · ");

/** Hours without clock times are taken (the `attendance-declared-hours` release toggle); reads always show them. */
export const useDeclaredHours = () => useReleaseToggle("attendance-declared-hours");

/** People as a count: "28 people". */
export const peopleText = (n: number) => t("attendance.people", { count: n });

/** A company holiday's date rule: every year on a month and day, or one date. */
export const ruleText = (h: ContractualHoliday) =>
  h.rule_kind === "YEARLY" ? t("attendanceHolidays.holiday.yearly", { month: h.month ?? 0, day: h.day ?? 0 }) : t("attendanceHolidays.holiday.once", { date: h.on_date ?? "" });

/** What is wrong with a person-day, in one sentence (A1 "what is wrong"). */
export function problemText(row: BoardRow): string {
  const r = row.day.recognition;
  const m = row.day.marks[0];
  if (!m) {
    // Nothing to say yet: the hours beside the bar tell when somebody at work came in.
    const kind = row.day.entry?.kind ?? "VOID";
    if (kind === "VOID" || kind === "CLOCK_IN_ONLY") return "";
    return t("attendanceRecords.board.fine", { recognised: duration(r.recognised) });
  }
  return t(`attendanceRecords.board.why.${m}`, {
    recognised: duration(r.recognised),
    late: duration(r.excess_open ?? r.early_unrecognised + r.late_unrecognised),
    minutes: r.late_in + r.early_out + r.away,
    start: row.day.entry?.segments[0] ? clock(row.day.entry.segments[0].start) : "",
  });
}

/** Why a day of a closed month takes nothing. The way to change it is the banner's to name, for whoever may use it. */
export const closedText = (date: string) => t("attendanceRecords.card.closed", { month: monthText(date.slice(0, 7)) });

/** The sentence for a closed or reopened month, and where its link goes (a closed month's to the lock behind it). */
export function monthStateText(state: PageState, month: string) {
  const m = monthText(month);
  if (state.state === "REOPENED") {
    return { text: state.relockAt ? t("attendanceRecords.month.reopened", { month: m, at: fmtDateTime(state.relockAt) }) : t("attendanceRecords.month.reopenedOpenEnded", { month: m }), link: t("attendanceRecords.month.locks"), unlock: undefined };
  }
  // Beside a pay group's lock no way is named: no unlock of the month opens it.
  return { text: t(state.lockId ? "attendanceRecords.month.closed" : state.noLock ? "attendanceRecords.month.closedNoLock" : "attendanceRecords.card.closed", { month: m }), link: t(state.lockId ? "attendanceRecords.month.requestUnlock" : "attendanceRecords.month.locks"), unlock: state.lockId ?? undefined };
}

export function provenanceLabel(code: string): string {
  const normalized = code.replace(/:/g, "_");
  const key = `attendance.pva.source.${normalized}`;
  return isMessageId(key) ? t(key) : code;
}

export function varianceTone(variance: number): "ok" | "info" | "warn" {
  if (variance === 0) return "ok";
  return variance > 0 ? "info" : "warn";
}

export function plannedVsActualSummaryText(pva: AttendancePlannedVsActual): string {
  return [
    t("attendance.pva.pair", {
      actual: duration(pva.actual_worked_minutes),
      scheduled: duration(pva.scheduled_minutes),
    }),
    t("attendance.pva.breakdown", {
      variance: signedDuration(pva.variance_minutes),
      overtime: duration(pva.overtime_minutes),
      night: duration(pva.night_minutes),
      holiday: duration(pva.holiday_minutes),
    }),
    provenanceLabel(pva.source_provenance),
  ].join(" · ");
}

type CloseCheck = ClosePreflight["checks"][number];

/** What a close check checks, with its count; each blocking mark row names its mark. */
export function closeCheckLabel(c: CloseCheck): string {
  const count = Number(c.note ?? 0);
  if (!Number.isFinite(count)) return c.note ?? c.key;
  if (c.key === "blocking_marks" && c.mark) return t("attendanceClose.check.mark", { mark: t(`attendanceRecords.mark.${c.mark}`), count });
  // The day page's word for them.
  if (c.key === "still_working") return `${t("attendanceOverview.day.part.clocked_in")} ${t("attendance.people", { count })}`;
  const id = c.key === "not_already_closed" && !c.ok ? "attendanceClose.check.already_closed" : `attendanceClose.check.${c.key}`;
  return isMessageId(id) ? t(id, { count }) : c.note ?? c.key;
}

/** What a close check means and what to do about it, said under its label; a check this screen does not know has none. */
export function closeCheckDetail(c: CloseCheck): string | undefined {
  const count = Number(c.note ?? 0);
  const id = c.key === "blocking_marks" && c.mark ? `attendanceClose.detail.mark.${c.mark}`
    : c.key === "not_already_closed" && !c.ok ? "attendanceClose.detail.already_closed"
    : `attendanceClose.detail.${c.key}`;
  return Number.isFinite(count) && isMessageId(id) ? t(id, { count }) : undefined;
}

/** A refused close names the checks that held it, from the refusal's own rows. */
export const closeRefusal = (error: unknown) => (code: string): string | undefined => {
  const checks = code === "close_blocked" ? closeBlockedOf(error) : [];
  return checks.length > 0 ? t("attendanceClose.refused", { checks: checks.map(closeCheckLabel).join(", ") }) : undefined;
};

/** What an after-close filter asks about. */
export const clockDifferenceText = (filter: ClockDifferenceFilter) => t(filter === "owed" ? "attendanceClose.after.owed" : "attendanceClose.after.scheduled");

/** How far a day clocked after the close falls short of its plan. */
export const shortText = ({ short_minutes: short }: { short_minutes?: number }) => (short ? t("attendanceClose.after.short", { time: fmtMinutes(short) }) : undefined);

type Outside = { left_out_minutes?: number; time_missing?: boolean };

/** The minutes clocked after a close that its record leaves out, or, without one, that are in no pay. */
export const outsideText = ({ entry_id, ...day }: Outside & { entry_id?: string }) => leftOutText([day], entry_id ? undefined : "attendanceClose.after.unpaid");

/** Why days of an open month came after a close: the payroll of the company, of some of the days or of some pay groups is locked. */
export function payrollLockText({ whole_month, pay_groups }: NonNullable<components["schemas"]["AttendanceMonthGridSummary"]["clock_difference_payroll_lock"]>, month: string) {
  if (whole_month) return t("attendanceClose.after.payrollLocked", { month: monthText(month) });
  if (!pay_groups.length) return t("attendanceClose.after.payrollLockedPart", { month: monthText(month) });
  return t("attendanceClose.after.payrollLockedGroups", { month: monthText(month), groups: pay_groups.join(", ") });
}

/** What stays out of the hours when these records are kept: said before the press that keeps them. The minutes that are known, and how many days miss a clock time beside them. */
export function leftOutText(days: readonly Outside[], out: "attendanceClose.keep.leftOut" | "attendanceClose.after.unpaid" = "attendanceClose.keep.leftOut") {
  const minutes = days.reduce((sum, d) => sum + (d.left_out_minutes ?? 0), 0);
  const missing = days.filter((d) => d.time_missing).length;
  return [minutes > 0 && t(out, { time: fmtMinutes(minutes) }), missing > 0 && t("attendanceClose.keep.unknown", { count: missing })].filter(Boolean).join(" · ");
}

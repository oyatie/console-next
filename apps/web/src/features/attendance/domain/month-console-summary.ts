// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components, operations } from "@console/api/schema";
import { todayKst } from "../../../lib/pure/today";
import { markTone } from "./day";
import { cellOn } from "./grid";

type GridRow = components["schemas"]["AttendanceGridRow"];
type Mark = components["schemas"]["AttendanceMark"];
type ClockDifference = components["schemas"]["AttendanceClockDifference"];

export type ClockDifferenceFilter = NonNullable<operations["readAttendanceMonthGrid"]["parameters"]["query"]["clock_difference"]>;
export type MonthFilter = "all" | "issues" | "overtime" | ClockDifferenceFilter;

/** The filters that ask the server for the days clocked after a close, whoever is loaded. */
export const clockDifferenceFilter = (filter: MonthFilter): ClockDifferenceFilter | undefined =>
  filter === "owed" || filter === "as_scheduled" ? filter : undefined;

export type OpenIssueRow = {
  key: string;
  employeeId: string;
  employeeNumber: string;
  name: string;
  own: boolean;
  date: string;
  /** `CLOCKED`: it has clock times and no record. */
  mark: Mark | "CLOCK_DIFFERENCE" | "CLOCKED";
  tone: "danger" | "warn" | "info";
  recognised: number;
  unrecognised: number;
  notWorked: number;
  short_minutes?: number;
  entry_id?: string;
  left_out_minutes?: number;
  time_missing?: boolean;
  clocked?: boolean;
  half_leave?: string[];
  off_work?: string;
};

const HOLIDAY_KINDS = new Set([
  "PUBLIC_HOLIDAY",
  "SUBSTITUTE_HOLIDAY",
  "ELECTION_DAY",
  "LABOR_DAY",
  "CONTRACTUAL_HOLIDAY",
]);

const SEVERITY_RANK: Record<"danger" | "warn" | "info", number> = {
  danger: 0,
  warn: 1,
  info: 2,
};

function isWeekday(isoDate: string): boolean {
  const day = new Date(`${isoDate}T00:00:00Z`).getUTCDay();
  return day >= 1 && day <= 5;
}

function primaryMark(marks: readonly Mark[], declared: boolean): { mark: Mark; tone: "danger" | "warn" | "info" } {
  let best = marks[0]!;
  let bestTone: "danger" | "warn" | "info" =
    (markTone(best, declared) as "danger" | "warn" | "info" | undefined) ?? "info";
  for (const m of marks.slice(1)) {
    const tone = (markTone(m, declared) as "danger" | "warn" | "info" | undefined) ?? "info";
    if (SEVERITY_RANK[tone] < SEVERITY_RANK[bestTone]) {
      best = m;
      bestTone = tone;
    }
  }
  return { mark: best, tone: bestTone };
}

/** Whether a day waits for the decision that `filter` asks about. */
const waits = (cell: GridRow["cells"][number], filter: ClockDifferenceFilter) => cell.clock_difference?.owed === (filter === "owed");

/** Work on a day off that was only clocked: the server marks none until it is recorded, and it is in no hours. Today may still be worked. */
export const onlyClocked = (c: GridRow["cells"][number]) => Boolean(c.clocked && !c.clock_difference && !c.marks?.length && c.date < todayKst());
const isOpen = (c: GridRow["cells"][number]) => Boolean(c.clock_difference?.owed || c.marks?.length || onlyClocked(c));
const hasIssue = (r: GridRow) => r.totals.blocking + r.totals.decision > 0 || r.cells.some(isOpen);

/** Pay may change by the day, and its record can stay as it is. */
export const toKeep = (late: ClockDifference | undefined) =>
  late?.owed && late.entry_id ? [{ ...late, entry_id: late.entry_id }] : [];

/** The records in a selection that HR can keep; nobody decides on their own. */
export function recordsToKeep(rows: readonly GridRow[], days: readonly string[]) {
  const shown = new Set(days);
  return rows.filter(r => !r.own).flatMap(r => r.cells.flatMap(c => (shown.has(c.date) ? toKeep(c.clock_difference) : [])));
}

export function summarizeMonth(rows: readonly GridRow[], total: number, days: readonly string[]) {
  const firstCells = rows[0]?.cells ?? [];
  const scheduledDays = firstCells.length
    ? firstCells.filter(c => c.plan_kind === "WORK").length
    : days.filter(isWeekday).length;
  const weekdayHolidays = firstCells.filter(c => HOLIDAY_KINDS.has(c.plan_kind) && isWeekday(c.date)).length;

  let recognisedMinutes = 0;
  let outsideMinutes = 0;
  let unapprovedMinutes = 0;
  let scheduledMinutes = 0;
  let actualWorkedMinutes = 0;
  let overtimeMinutes = 0;
  let nightMinutes = 0;
  let holidayMinutes = 0;
  let varianceMinutes = 0;
  let hasPlannedVsActual = false;
  let blockingCount = 0;
  let decisionCount = 0;
  let issuePeopleCount = 0;
  let overtimePeopleCount = 0;

  for (const r of rows) {
    const { totals } = r;
    recognisedMinutes += totals.recognised;
    const outside = r.totals.outside_scheduled ?? r.totals.approved + r.totals.unrecognised;
    outsideMinutes += outside;
    unapprovedMinutes += r.totals.unrecognised;
    if (totals.planned_minutes !== undefined || totals.variance_minutes !== undefined) {
      hasPlannedVsActual = true;
      scheduledMinutes += totals.planned_minutes ?? 0;
      actualWorkedMinutes += totals.recognised;
      overtimeMinutes += totals.overtime_minutes ?? 0;
      nightMinutes += totals.night_minutes ?? 0;
      holidayMinutes += totals.holiday_minutes ?? 0;
      varianceMinutes += totals.variance_minutes ?? 0;
    }
    blockingCount += r.totals.blocking;
    decisionCount += r.totals.decision;
    if (hasIssue(r)) {
      issuePeopleCount += 1;
    }
    if (outside > 0) overtimePeopleCount += 1;
  }

  return {
    total,
    scheduledDays,
    weekdayHolidays,
    recognisedMinutes,
    outsideMinutes,
    unapprovedMinutes,
    scheduledMinutes,
    actualWorkedMinutes,
    overtimeMinutes,
    nightMinutes,
    holidayMinutes,
    varianceMinutes,
    hasPlannedVsActual,
    blockingCount,
    decisionCount,
    issuePeopleCount,
    overtimePeopleCount,
  };
}

/** The month's numbers: the server's, over everybody, where it sent them, else those of the rows loaded. */
export function monthSummary(rows: readonly GridRow[], total: number, days: readonly string[], server: components["schemas"]["AttendanceMonthGridSummary"] | undefined) {
  const local = summarizeMonth(rows, total, days);
  if (!server) return local;
  return {
    ...local,
    scheduledDays: server.scheduled_days,
    weekdayHolidays: server.weekday_holidays,
    recognisedMinutes: server.recognised_minutes,
    outsideMinutes: server.outside_minutes,
    unapprovedMinutes: server.unapproved_minutes,
    ...(server.scheduled_minutes !== undefined
      ? {
          hasPlannedVsActual: true,
          scheduledMinutes: server.scheduled_minutes,
          actualWorkedMinutes: server.recognised_minutes,
          overtimeMinutes: server.overtime_minutes ?? local.overtimeMinutes,
          nightMinutes: server.night_minutes ?? local.nightMinutes,
          holidayMinutes: server.holiday_minutes ?? local.holidayMinutes,
          varianceMinutes: server.variance_minutes ?? local.varianceMinutes,
        }
      : {}),
    blockingCount: server.blocking_count,
    decisionCount: server.decision_count,
    overtimePeopleCount: server.overtime_people_count,
    // Keep filterMonthRows(..., "issues") parity when rows include LATE/ABSENT info marks.
    issuePeopleCount: Math.max(server.issue_people_count, local.issuePeopleCount),
  };
}

export function filterMonthRows(rows: readonly GridRow[], filter: MonthFilter): readonly GridRow[] {
  if (filter === "issues") {
    return rows.filter(hasIssue);
  }
  if (filter === "overtime") {
    return rows.filter(r => (r.totals.outside_scheduled ?? r.totals.approved + r.totals.unrecognised) > 0);
  }
  if (filter !== "all") {
    return rows.filter(r => r.cells.some(c => waits(c, filter)));
  }
  return rows;
}

/** The days with something open, or, under an after-close filter, the days it asks about. */
export function extractOpenIssues(rows: readonly GridRow[], filter?: ClockDifferenceFilter): OpenIssueRow[] {
  const items: OpenIssueRow[] = [];
  for (const row of rows) {
    for (const cell of row.cells) {
      if (!(filter ? waits(cell, filter) : isOpen(cell))) continue;
      const late = filter || cell.clock_difference?.owed;
      const { mark, tone } = late ? { mark: "CLOCK_DIFFERENCE" as const, tone: filter === "as_scheduled" ? "info" as const : "warn" as const }
        : onlyClocked(cell) ? { mark: "CLOCKED" as const, tone: "warn" as const } : primaryMark(cell.marks ?? [], cell.entry_kind === "DECLARED");
      items.push({
        key: `${row.employee_id}|${cell.date}`,
        employeeId: row.employee_id,
        employeeNumber: row.employee_number ?? "",
        name: row.name,
        own: row.own,
        date: cell.date,
        mark: cell.clocked && mark === "NO_RECORD" ? "CLOCKED" : mark,
        tone,
        recognised: cell.recognised,
        unrecognised: cell.unrecognised,
        notWorked: cell.not_worked,
        short_minutes: cell.clock_difference?.short_minutes,
        entry_id: cell.clock_difference?.entry_id,
        left_out_minutes: cell.clock_difference?.left_out_minutes,
        time_missing: cell.clock_difference?.time_missing,
        clocked: cell.clocked,
        half_leave: cell.half_leave,
        off_work: cell.off_work,
      });
    }
  }
  // Pay may change by the days clocked after the close, and nothing else asks about them. A mark from a newer server has a tone of its own.
  const rank = (item: OpenIssueRow) => (item.mark === "CLOCK_DIFFERENCE" ? -1 : SEVERITY_RANK[item.tone] ?? SEVERITY_RANK.info);
  items.sort((a, b) => {
    const rankDiff = rank(a) - rank(b);
    if (rankDiff !== 0) return rankDiff;
    const dateDiff = a.date.localeCompare(b.date);
    if (dateDiff !== 0) return dateDiff;
    return a.employeeNumber.localeCompare(b.employeeNumber);
  });
  return items;
}

export function summarizeDailyFooter(rows: readonly GridRow[], days: readonly string[]) {
  const workedCount = days.map(() => 0);
  const approvedOtMinutes = days.map(() => 0);
  let recognisedMinutes = 0;
  let outsideMinutes = 0;
  let unapprovedMinutes = 0;
  let issueCount = 0;

  for (const row of rows) {
    recognisedMinutes += row.totals.recognised;
    outsideMinutes += row.totals.outside_scheduled ?? row.totals.approved + row.totals.unrecognised;
    unapprovedMinutes += row.totals.unrecognised;
    for (const [c, date] of days.entries()) {
      const cell = cellOn(row, date);
      if (!cell) continue;
      if (cell.recognised > 0) workedCount[c]! += 1;
      if (isOpen(cell)) issueCount += 1;
      const isHolidayOrRest = cell.plan_kind !== "WORK" && cell.plan_kind !== "NO_SCHEDULE";
      const approved = isHolidayOrRest
        ? Math.max(0, cell.recognised - cell.unrecognised)
        : Math.max(0, cell.recognised - 480 - cell.unrecognised);
      approvedOtMinutes[c]! += approved;
    }
  }

  return {
    workedCount,
    approvedOtMinutes,
    recognisedMinutes,
    outsideMinutes,
    unapprovedMinutes,
    issueCount,
  };
}

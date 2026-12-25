// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { addDays, isDate, nextMonday } from "../../../ui/date/days";

type S = components["schemas"];

/** Snaps any `YYYY-MM-DD` date to its ISO week Monday (YYYY-MM-DD). */
export function isoMondayOf(date: string): string {
  if (!isDate(date)) return date;
  return addDays(nextMonday(date), -7);
}

/** Shifts an ISO date by `deltaWeeks` weeks and snaps to ISO Monday. */
export function shiftIsoWeek(date: string, deltaWeeks: number): string {
  return isoMondayOf(addDays(isoMondayOf(date), deltaWeeks * 7));
}

/** Counts scheduled working days in a self-service attendance calendar. */
export function countScheduledWorkDays(calendar: S["AttendanceScheduleCalendar"] | undefined): number {
  if (!calendar) return 0;
  return calendar.days.filter(d => d.kind === "WORK").length;
}

/** Counts open exceptions in a page of own attendance exceptions. */
export function countOpenOwnExceptions(items: readonly S["OwnAttendanceException"][] | undefined): number {
  if (!items) return 0;
  return items.filter(item => item.status === "OPEN").length;
}

/** Computes the next natural punch kind from the most recent recorded attendance state. */
export function nextPunchKind(records: readonly S["EmployeeAttendanceRecord"][] | undefined): S["AttendanceRecordKind"] {
  const latest = records?.[0];
  if (!latest) return "CLOCK_IN";
  return latest.state_after === "OFF_DUTY" ? "CLOCK_IN" : "CLOCK_OUT";
}

/** The shift this person has not clocked out of, as the server judges it by the planned end. */
export type OpenShift = { work_date: string; missing_out: boolean; next: "CLOCK_OUT" | "CLOCK_IN" };

/**
 * The clock-ins with no clock-out after them, from records newest first: at work still, or never clocked out.
 * As the server pairs them, a clock-out closes a clock-in of its own work date or of the day before.
 */
export function openClockIns(records: readonly S["EmployeeAttendanceRecord"][], shift: OpenShift | undefined): ReadonlyMap<string, "WORKING" | "MISSING_OUT"> {
  const open = new Map<string, "WORKING" | "MISSING_OUT">();
  let next: S["EmployeeAttendanceRecord"] | undefined;
  for (const r of records) {
    if (r.kind === "CLOCK_IN" && !(next?.kind === "CLOCK_OUT" && next.work_date <= addDays(r.work_date, 1))) {
      if (next || shift?.missing_out) open.set(r.id, "MISSING_OUT");
      // Nothing is left open once the day has its record.
      else if (shift?.next !== "CLOCK_IN") open.set(r.id, "WORKING");
    }
    if (r.kind === "CLOCK_IN" || r.kind === "CLOCK_OUT") next = r;
  }
  return open;
}

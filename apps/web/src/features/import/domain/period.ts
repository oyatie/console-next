// SPDX-License-Identifier: LicenseRef-Proprietary
import { todayKst } from "../../../lib/pure/today";
import type { ImportPreview } from "./contract";

/** The server read days and hours worked but left them out: the upload named no pay period. */
export function periodMissing(preview: ImportPreview): boolean {
  const notes = (preview.mapping_profile as { notes?: unknown } | null)?.notes;
  return Array.isArray(notes) && notes.some((n) => (n as { reason?: unknown } | null)?.reason === "work_period_missing");
}

const WORKED = ["work_days", "regular_hours", "overtime_hours", "night_hours", "holiday_hours"];

/** The file has days or hours worked connected: a pay run takes those from the month closed under attendance, never from here. */
export const workedRead = (preview: Pick<ImportPreview, "columns"> | undefined) => Boolean(preview?.columns.some((c) => WORKED.includes(c.target ?? "")));

/** The first and last day of a calendar month (`YYYY-MM`). */
export function monthPeriod(month: string): { start: string; end: string } {
  const [year, m] = month.split("-").map(Number) as [number, number];
  // Day 0 of the next month is the last day of this one.
  const days = new Date(Date.UTC(year, m, 0)).getUTCDate();
  return { start: `${month}-01`, end: `${month}-${String(days).padStart(2, "0")}` };
}

/** The calendar month before `today` (KST), the period a month's attendance file is most often for. */
export function lastMonth(today = todayKst()): { start: string; end: string } {
  const [y, m] = today.split("-").map(Number) as [number, number];
  return monthPeriod(m === 1 ? `${y - 1}-12` : `${y}-${String(m - 1).padStart(2, "0")}`);
}

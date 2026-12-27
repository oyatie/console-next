// SPDX-License-Identifier: LicenseRef-Proprietary
// The signed-in person's month as their desk arranges it. Every minute comes from the server; this only picks and adds.
import type { components } from "@console/api/schema";
import { addDays } from "../../../ui/date/days";
import { isoMondayOf } from "./week";

type S = components["schemas"];
export type OwnMonth = S["OwnAttendanceMonth"];
export type OwnDay = OwnMonth["days"][number];
export type OwnWeek = OwnMonth["weeks"][number];
export type OwnOvertime = OwnMonth["overtime"][number];
export type OwnEntry = S["OwnAttendanceEntry"];

const touches = (week: string, month: string) => week.startsWith(month) || addDays(week, 6).startsWith(month);

/** The week shown beside a month: the asked one if it touches the month, else this week, else the month's first. */
export function weekShown(month: string, asked: string | undefined, today: string): string {
  return [asked ?? today, today].map(isoMondayOf).find(week => touches(week, month)) ?? isoMondayOf(`${month}-01`);
}

/** The month to show with a week: the one on screen while the week touches it. */
export const monthOfWeek = (week: string, month: string) => (touches(week, month) ? month : week.slice(0, 7));

/** A day off by the schedule: a rest day or a holiday. */
export const isRestDay = ({ plan }: OwnDay) => plan.kind !== "WORK" && plan.kind !== "NO_SCHEDULE";

const isRefused = (o: OwnOvertime) => o.status === "REJECTED" || o.status === "NOT_WORK";

/** Refused overtime minutes by date. */
export function refusedByDate(data: OwnMonth): ReadonlyMap<string, number> {
  const out = new Map<string, number>();
  for (const o of data.overtime.filter(isRefused)) out.set(o.date, (out.get(o.date) ?? 0) + o.minutes);
  return out;
}

/** The month's own totals: days and minutes worked, and days not counted yet; scheduled workdays and how many have come; overtime approved and worked, approved and still to come, undecided, and refusals. */
export function monthFigures(data: OwnMonth, today: string) {
  const days = data.days.filter(d => d.date.startsWith(data.month));
  const sum = (of: (d: OwnDay) => number) => days.reduce((n, d) => n + of(d), 0);
  const scheduled = days.filter(d => d.plan.kind === "WORK");
  return {
    days: days.filter(d => d.worked_minutes).length,
    minutes: sum(d => d.worked_minutes ?? 0),
    night: sum(d => d.night_minutes ?? 0),
    uncounted: days.filter(d => d.date < today && d.worked_minutes === undefined && (d.entry || d.clock)).length,
    scheduled: scheduled.length,
    elapsed: scheduled.filter(d => d.date <= today).length,
    approved: sum(d => d.approved_minutes),
    planned: sum(d => (isRestDay(d) ? 0 : d.planned_overtime_minutes)),
    plannedOnRestDays: sum(d => (isRestDay(d) ? d.planned_overtime_minutes : 0)),
    waiting: sum(d => d.waiting_minutes),
    refused: data.overtime.filter(isRefused).length,
  };
}

/** The minutes scheduled in a week, whatever the weekly line is. */
export const scheduledMinutes = (days: readonly OwnDay[]) => days.reduce((n, { plan }) => n + (plan.kind === "WORK" ? plan.shift?.minutes ?? 0 : 0), 0);

/** What a week still holds: to come up to its standard, past the standard, and left under the statutory limit. */
export function weekBar({ worked_minutes: worked, projected_minutes: projected, standard_minutes: standard, limit_minutes: limit }: OwnWeek) {
  return {
    toStandard: Math.max(0, Math.min(projected, standard) - worked),
    over: Math.max(0, projected - standard),
    left: limit === undefined ? undefined : Math.max(0, limit - projected),
  };
}

/** Marks shown as overtime waiting for a decision, not as the day's state. */
const OVERTIME_MARKS: ReadonlySet<string> = new Set(["UNAPPROVED_EXCESS", "WORK_ON_REST_DAY"]);

/** One word for a day: at work or never clocked out, clocked but not counted, what is wrong with it, what was recorded, why no record was owed, or planned. */
export function dayState(day: OwnDay) {
  const kind = day.entry?.kind;
  const open = kind === "CLOCK_IN_ONLY" || (day.clock?.in_minutes !== undefined && day.clock.out_minutes === undefined);
  if (open) return day.missing_out ? "MISSING_OUT" : "WORKING";
  if (day.clock) return "UNCOUNTED";
  // Hours typed in need no schedule to be counted.
  const mark = day.marks.find(m => !OVERTIME_MARKS.has(m) && !(m === "NO_SCHEDULE" && kind === "DECLARED"));
  if (mark) return mark;
  if (kind === "TIMES" || kind === "DECLARED") return "DONE";
  if (kind) return kind;
  if (day.off_work) return day.off_work;
  return day.expected_minutes > 0 ? "PLANNED" : null;
}

/** Hours as a month cell prints them: "2", else "1:30". */
export const compactHours = (minutes: number) =>
  minutes % 60 === 0 ? String(minutes / 60) : `${Math.floor(minutes / 60)}:${String(minutes % 60).padStart(2, "0")}`;

/** One line of my days: a day, or with `to` the days from it that nobody has planned yet. */
export type DayLine = { day: OwnDay; to?: string };

const unplanned = ({ plan, entry, clock, off_work }: OwnDay) => plan.kind === "NO_SCHEDULE" && !entry && !clock && !off_work;

/** Days in order, a line each; those nobody has planned yet share one. */
export function dayLines(days: readonly OwnDay[]): DayLine[] {
  const lines: DayLine[] = [];
  for (const day of days) {
    const last = lines.at(-1);
    if (last && unplanned(last.day) && unplanned(day) && day.date === addDays(last.to ?? last.day.date, 1)) last.to = day.date;
    else lines.push({ day });
  }
  return lines;
}

/** Today, then what is still to come, then the days gone by with the newest first; none for a month without today in it. */
export function dayGroups(days: readonly OwnDay[], today: string): { id: "today" | "upcoming" | "past"; lines: DayLine[] }[] | undefined {
  if (!days.some(d => d.date === today)) return undefined;
  return ([
    { id: "today", lines: dayLines(days.filter(d => d.date === today)) },
    { id: "upcoming", lines: dayLines(days.filter(d => d.date > today)) },
    { id: "past", lines: dayLines(days.filter(d => d.date < today)).reverse() },
  ] as const).filter(g => g.lines.length > 0);
}

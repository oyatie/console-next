// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import type { OwnDay, OwnEntry } from "./domain/own-month";
import { clockedText, clockText, entryText, leftOutText, overtimeOf, planParts, planText, shiftParts, stateText, weekTimes } from "./present";

beforeAll(() => loadCatalog("ko"));

const day = (over: Partial<OwnDay> = {}): OwnDay => ({
  date: "2026-11-14",
  plan: { kind: "WORK", holiday_work: false, shift: { start: 1320, end: 1860, breaks: [] } },
  expected_minutes: 0,
  approved_minutes: 0,
  planned_overtime_minutes: 0,
  waiting_minutes: 0,
  marks: [],
  ...over,
});

test("a time after midnight says it is the next day's", () => {
  expect(clockText(1140)).toBe("19:00");
  expect(planText(day())).toBe(t("attendancePatterns.shift.span", { start: "22:00", end: t("attendancePatterns.clock.next", { time: "07:00" }) }));
});

test("a shift says when each break is, one over midnight included", () => {
  const breaks = (...at: [number, number][]) => at.map(([start, end]) => ({ start, end }));
  const says = (span: string, ...rest: string[]) => [span, ...rest.map(time => `${t("attendanceOverview.interval.BREAK")} ${time}`)];
  expect(shiftParts({ start: 420, end: 1200, breaks: breaks([570, 590], [780, 1020], [1100, 1140]) })).toEqual(says("07:00–20:00", "09:30–09:50", "13:00–17:00", "18:20–19:00"));
  expect(shiftParts({ start: 1320, end: 1860, breaks: breaks([1410, 1470], [1620, 1650]) })).toEqual(says(planText(day()), "23:30–00:30", "03:00–03:30"));
  expect(shiftParts({ start: 540, end: 780, breaks: [] })).toEqual(["09:00–13:00"]);
});

test("a planned day has the breaks of the shift that is worked, and none on a day off", () => {
  const shift = { start: 480, end: 1020, breaks: [{ start: 720, end: 780 }] };
  const rest = `${t("attendanceOverview.interval.BREAK")} 12:00–13:00`;
  for (const over of [{}, { half_leave: ["PM"] }, { plan: { kind: "WEEKLY_HOLIDAY", holiday_work: true, shift } }] as Partial<OwnDay>[]) {
    const own = day({ plan: { kind: "WORK", holiday_work: false, shift }, ...over });
    expect(planParts(own)).toEqual([planText(own), rest]);
  }
  for (const over of [{ off_work: "ANNUAL_LEAVE" }, { plan: { kind: "PUBLIC_HOLIDAY", holiday_work: false, shift } }] as Partial<OwnDay>[]) {
    const own = day({ plan: { kind: "WORK", holiday_work: false, shift }, ...over });
    expect(planParts(own)).toEqual([planText(own)]);
  }
});

test("leave names itself before the shift it replaces, and a holiday by its name", () => {
  expect(planText(day({ off_work: "ANNUAL_LEAVE" }))).toBe(t("attendanceRecords.offWork.ANNUAL_LEAVE"));
  expect(planText(day({ plan: { kind: "CONTRACTUAL_HOLIDAY", holiday_work: false, holiday_name: "Founding day" } }))).toBe("Founding day");
});

test("leave of half a day names its half beside the shift", () => {
  const shift = planText(day());
  expect(planText(day({ half_leave: ["AM"] }))).toBe(`${t("leave.type.halfAm")} · ${shift}`);
  expect(planText(day({ half_leave: ["AM", "PM"] }))).toBe(`${t("leave.type.halfAm")} · ${t("leave.type.halfPm")} · ${shift}`);
  expect(stateText("UNCOUNTED")).toBe(t("me.attendance.desk.state.UNCOUNTED"));
});

test("a record that HR kept says what it leaves out, and beside any record stand the times clocked since", () => {
  expect(leftOutText(day({ kept: { left_out_minutes: 180 } }))).toBe(t("attendanceClose.keep.leftOut", { time: fmtMinutes(180) }));
  expect(leftOutText(day({ kept: {} }))).toBeUndefined();
  expect(leftOutText(day({ left_out_minutes: 5 }))).toBe(t("attendanceClose.keep.leftOut", { time: fmtMinutes(5) }));
  const entry: OwnEntry = { kind: "TIMES", segments: [{ start: 540, end: 1080 }] };
  const clock = { in_minutes: 540, out_minutes: 1260 };
  const nine = t("me.attendance.desk.week.clocked", { time: "09:00" });
  const late = t("me.attendance.desk.week.clocked", { time: "21:00" });
  const beside = (entry: OwnEntry) => [clockedText(day({ entry, clock }), "in_minutes"), clockedText(day({ entry, clock }), "out_minutes")];
  expect(beside(entry)).toEqual([undefined, late]);
  expect(beside({ kind: "CLOCK_IN_ONLY", segments: [{ start: 540, end: 540 }] })).toEqual([undefined, late]);
  expect(beside({ kind: "ABSENT", segments: [] })).toEqual([nine, late]);
  // Without a record the day's own columns say it.
  expect(clockedText(day({ clock: { out_minutes: 1260 } }), "out_minutes")).toBeUndefined();
});

test("the week never says one time twice: the record's, the clock's below it where that differs, or the clock's alone", () => {
  const clock = { in_minutes: 540, out_minutes: 1260 };
  const times = (entry?: OwnEntry) => [weekTimes(day({ entry, clock }), "in_minutes"), weekTimes(day({ entry, clock }), "out_minutes")];
  const clocked = t("me.attendance.desk.week.clocked", { time: "21:00" });
  expect(times({ kind: "TIMES", segments: [{ start: 540, end: 720 }, { start: 780, end: 1080 }] })).toEqual([["09:00"], ["18:00", clocked]]);
  for (const entry of [undefined, { kind: "DECLARED", segments: [] }, { kind: "ABSENT", segments: [] }, { kind: "CLOCK_IN_ONLY", segments: [{ start: 540, end: 540 }] }] as (OwnEntry | undefined)[])
    expect(times(entry)).toEqual([["09:00"], ["21:00"]]);
  expect(weekTimes(day(), "in_minutes")).toEqual(["—"]);
});

test("a split day lists each of its spells", () => {
  expect(entryText({ kind: "TIMES", segments: [{ start: 480, end: 720 }, { start: 780, end: 1020 }] })).toBe("08:00–12:00, 13:00–17:00");
});

test("a day's overtime puts what waits first, then what was refused, then what was approved", () => {
  const marks = overtimeOf(day({ waiting_minutes: 90, approved_minutes: 60, planned_overtime_minutes: 60 }), 30);
  expect(marks.map(m => [m.tone, m.text])).toEqual([["unapproved", "+1:30"], ["refused", "0:30"], ["overtime", "+2"]]);
  expect(overtimeOf(day({ plan: { kind: "REST_DAY", holiday_work: false }, approved_minutes: 240 }), 0)).toMatchObject([{ tone: "holiday", minutes: 240 }]);
  expect(overtimeOf(day(), 0)).toEqual([]);
});

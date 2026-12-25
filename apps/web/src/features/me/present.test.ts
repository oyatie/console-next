// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtMinutes } from "@console/i18n/format";
import type { OwnDay, OwnEntry } from "./domain/own-month";
import { clockedText, clockText, entryText, leftOutText, overtimeOf, planText, stateText } from "./present";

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
  const entry: OwnEntry = { kind: "TIMES", segments: [{ start: 540, end: 1080 }] };
  const beside = day({ entry, clock: { out_minutes: 1260 } });
  expect(clockedText(beside, "out_minutes")).toBe(t("me.attendance.desk.week.clocked", { time: "21:00" }));
  expect(clockedText(beside, "in_minutes")).toBeUndefined();
  // Without a record the day's own columns say it.
  expect(clockedText(day({ clock: { out_minutes: 1260 } }), "out_minutes")).toBeUndefined();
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

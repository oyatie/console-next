// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { compactHours, dayGroups, dayState, monthFigures, monthOfWeek, weekBar, weekShown, type OwnDay, type OwnMonth } from "./own-month";

const day = (date: string, over: Partial<OwnDay> = {}): OwnDay => ({
  date,
  plan: { kind: "WORK", holiday_work: false, shift: { start: 480, end: 1020, breaks: [] } },
  expected_minutes: 0,
  approved_minutes: 0,
  planned_overtime_minutes: 0,
  waiting_minutes: 0,
  marks: [],
  ...over,
});
const rest = { kind: "REST_DAY", holiday_work: false } as const;

test("a month shows the asked week when it touches the month, else this week, else its first", () => {
  expect(weekShown("2026-11", "2026-11-18", "2026-11-10")).toBe("2026-11-16");
  expect(weekShown("2026-11", undefined, "2026-11-10")).toBe("2026-11-09");
  // The week of 26 October ends on 1 November, so it belongs to both months.
  expect(weekShown("2026-11", "2026-10-28", "2026-11-10")).toBe("2026-10-26");
  expect(weekShown("2026-10", undefined, "2026-11-10")).toBe("2026-09-28");
  expect(weekShown("2026-10", "2026-11-10", "2026-11-10")).toBe("2026-09-28");
});

test("a week past the month's edge opens the month it lies in", () => {
  expect(monthOfWeek("2026-10-26", "2026-11")).toBe("2026-11");
  expect(monthOfWeek("2026-10-26", "2026-10")).toBe("2026-10");
  expect(monthOfWeek("2026-10-19", "2026-11")).toBe("2026-10");
  expect(monthOfWeek("2026-12-07", "2026-11")).toBe("2026-12");
});

test("the month's figures leave out the neighbouring days of its first and last week", () => {
  const data: OwnMonth = {
    month: "2026-11",
    weeks: [],
    corrections: [],
    overtime: [
      { date: "2026-11-06", status: "WAITING", minutes: 90 },
      { date: "2026-11-02", status: "REJECTED", minutes: 60 },
      { date: "2026-11-03", status: "NOT_WORK", minutes: 40 },
    ],
    days: [
      day("2026-10-30", { approved_minutes: 600, waiting_minutes: 600, worked_minutes: 600, night_minutes: 60 }),
      day("2026-11-03", { approved_minutes: 120, worked_minutes: 600, night_minutes: 60 }),
      day("2026-11-06", { waiting_minutes: 90, clock: { in_minutes: 480, out_minutes: 1110 } }),
      // On leave: nothing worked, and nothing to count either.
      day("2026-11-05", { off_work: "ANNUAL_LEAVE" }),
      day("2026-11-10"),
      day("2026-11-12", { planned_overtime_minutes: 120 }),
      day("2026-11-14", { plan: rest, planned_overtime_minutes: 240 }),
    ],
  };
  expect(monthFigures(data, "2026-11-10")).toEqual({
    days: 1, minutes: 600, night: 60, uncounted: 1, scheduled: 5, elapsed: 4, approved: 120, planned: 120, plannedOnRestDays: 240, waiting: 90, refused: 2,
  });
});

test("a week's bar splits what is still to come at the standard and never goes below zero", () => {
  const week = { week_start: "2026-11-09", tone: "WARN", standard_minutes: 2400, limit_minutes: 3120, uncounted_days: 0 } as const;
  expect(weekBar({ ...week, worked_minutes: 672, projected_minutes: 2880 })).toEqual({ toStandard: 1728, over: 480, left: 240 });
  expect(weekBar({ ...week, worked_minutes: 2700, projected_minutes: 3180 })).toEqual({ toStandard: 0, over: 780, left: 0 });
  expect(weekBar({ ...week, limit_minutes: undefined, worked_minutes: 0, projected_minutes: 0 })).toEqual({ toStandard: 0, over: 0, left: undefined });
});

test("a day's state is its record, then its leave, then what is still to come", () => {
  const inOnly = { kind: "CLOCK_IN_ONLY" as const, segments: [{ start: 472, end: 472 }] };
  expect(dayState(day("2026-11-10", { entry: inOnly, marks: ["MISSING_OUT"] }))).toBe("WORKING");
  expect(dayState(day("2026-11-10", { entry: inOnly, marks: ["MISSING_OUT"], missing_out: true }))).toBe("MISSING_OUT");
  expect(dayState(day("2026-11-09", { entry: { kind: "TIMES", segments: [] }, marks: ["UNAPPROVED_EXCESS"] }))).toBe("DONE");
  expect(dayState(day("2026-11-09", { entry: { kind: "TIMES", segments: [] }, marks: ["UNAPPROVED_EXCESS", "LATE"] }))).toBe("LATE");
  expect(dayState(day("2026-11-09", { entry: { kind: "BUSINESS_TRIP", segments: [] } }))).toBe("BUSINESS_TRIP");
  expect(dayState(day("2026-11-09", { off_work: "ANNUAL_LEAVE" }))).toBe("ANNUAL_LEAVE");
  expect(dayState(day("2026-11-09", { marks: ["NO_RECORD"] }))).toBe("NO_RECORD");
  expect(dayState(day("2026-11-11", { expected_minutes: 480 }))).toBe("PLANNED");
  expect(dayState(day("2026-11-15", { plan: rest }))).toBeNull();
});

test("clock times with no record say so, and a clock-in alone is at work until its shift should have ended", () => {
  const clock = { in_minutes: 475, out_minutes: 1148 };
  expect(dayState(day("2026-11-09", { clock, marks: ["NO_RECORD"] }))).toBe("UNCOUNTED");
  expect(dayState(day("2026-11-09", { clock: { out_minutes: 1148 }, marks: ["NO_RECORD"] }))).toBe("UNCOUNTED");
  // A night shift is still at work on the date after its own.
  expect(dayState(day("2026-11-09", { clock: { in_minutes: 1320 } }))).toBe("WORKING");
  expect(dayState(day("2026-11-10", { clock: { in_minutes: 472 }, missing_out: true, expected_minutes: 480 }))).toBe("MISSING_OUT");
});

test("typed hours need no schedule, and still show what else is wrong with them", () => {
  const entry = { kind: "DECLARED", segments: [], declared: { plain: 480 } } as OwnDay["entry"];
  const shown = (marks: OwnDay["marks"]) => dayState(day("2026-11-09", { entry, marks }));
  expect(shown(["NO_SCHEDULE"])).toBe("DONE");
  expect(shown(["NO_SCHEDULE", "LATE"])).toBe("LATE");
});

test("a grid cell prints whole hours bare and minutes in full", () => {
  expect(compactHours(120)).toBe("2");
  expect(compactHours(90)).toBe("1:30");
  expect(compactHours(65)).toBe("1:05");
});

test("my days start with today, then what is to come, then the newest day gone by; days nobody planned are one line", () => {
  const open = { kind: "NO_SCHEDULE", holiday_work: false } as const;
  const days = [
    day("2026-11-01", { plan: open }), day("2026-11-02", { plan: open }), day("2026-11-03", { plan: open, clock: { in_minutes: 480 } }), day("2026-11-04"),
    day("2026-11-05"),
    day("2026-11-06"), day("2026-11-07", { plan: open }), day("2026-11-08", { plan: open }), day("2026-11-10", { plan: open }),
  ];
  const lines = (today: string) => dayGroups(days, today)?.map(g => [g.id, g.lines.map(l => l.day.date.slice(8) + (l.to ? `-${l.to.slice(8)}` : "")).join(" ")]);
  expect(lines("2026-11-05")).toEqual([["today", "05"], ["upcoming", "06 07-08 10"], ["past", "04 03 01-02"]]);
  // Another month has no groups: it is read from its first day on.
  expect(lines("2026-12-05")).toBeUndefined();
  expect(dayGroups([day("2026-11-05")], "2026-11-05")?.map(g => g.id)).toEqual(["today"]);
});

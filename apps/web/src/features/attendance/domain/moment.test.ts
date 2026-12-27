// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { components } from "@console/api/schema";
import { atWork, onDuty } from "./moment";

type S = components["schemas"];
const recognition = { recorded: 0, recognised: 0, regular: 0, approved: 0, early_unrecognised: 0, late_unrecognised: 0, late_in: 0, early_out: 0, away: 0, approval_unused: 0 };
const shift = (start: number, end: number, breaks: S["AttendanceWindow"][] = []) => ({ kind: "WORK" as const, holiday_work: false, shift: { start, end, breaks } });
const entry = (kind: S["AttendanceEntryKind"], segments: S["AttendanceWindow"][] = []) => ({ kind, segments }) as S["AttendanceEntry"];
const day = (plan: S["AttendancePlan"], rest: Partial<S["AttendanceDay"]> = {}): S["AttendanceDay"] => ({ date: "2026-12-31", plan, marks: [], recognition, ...rest });
const DAY = shift(540, 1080, [{ start: 720, end: 780 }]);
const NIGHT = shift(1320, 1860, [{ start: 1560, end: 1620 }]);
const AT = (h: number, m = 0) => h * 60 + m;

test.each([
  ["the first minute of the shift", DAY, AT(9), "work"],
  ["the minute it ends", DAY, AT(18), null],
  ["the minute before it", DAY, AT(8, 59), null],
  ["its break", DAY, AT(12, 30), "break"],
  ["a night shift before midnight", NIGHT, AT(23, 30), "work"],
  ["a night shift after midnight, in minutes of its own date", NIGHT, AT(24 + 6, 59), "work"],
  ["a night shift's break after midnight", NIGHT, AT(24 + 2), "break"],
  ["a rest day", { kind: "REST_DAY" as const, holiday_work: false }, AT(12), null],
  ["a day without a schedule", { kind: "NO_SCHEDULE" as const, holiday_work: false }, AT(12), null],
  ["approved work on a holiday", { ...DAY, kind: "PUBLIC_HOLIDAY" as const, holiday_work: true }, AT(10), "work"],
  ["a holiday whose usual shift is off", { ...DAY, kind: "PUBLIC_HOLIDAY" as const }, AT(10), null],
])("%s", (_, plan, at, expected) => {
  expect(atWork(day(plan), at)).toBe(expected);
});

test("what was recorded says more than the schedule", () => {
  const late = day(DAY, { entry: entry("TIMES", [{ start: 600, end: 1200 }]) });
  expect(atWork(late, AT(9, 30))).toBeNull();
  expect(atWork(late, AT(19))).toBe("work");
  expect(atWork(late, AT(12, 30))).toBe("break");
  expect(atWork(day(DAY, { entry: entry("ABSENT") }), AT(10))).toBeNull();
  // Hours without clock times, a trip or work elsewhere say that the day was worked, not when: the shift does.
  for (const kind of ["DECLARED", "BUSINESS_TRIP", "OUTSIDE_WORK", "VOID"] as const) expect(atWork(day(DAY, { entry: entry(kind) }), AT(10)), kind).toBe("work");
  // Clocked in and not out: at work from then, until the shift is over.
  const open = day(DAY, { entry: entry("CLOCK_IN_ONLY", [{ start: 550, end: 550 }]) });
  expect([AT(9, 5), AT(9, 10), AT(17, 59), AT(18)].map(at => atWork(open, at))).toEqual([null, "work", "work", null]);
  // Without a shift the day itself is the end, so a clock-out missed yesterday puts nobody at work today.
  const alone = day({ kind: "NO_SCHEDULE", holiday_work: false }, { entry: entry("CLOCK_IN_ONLY", [{ start: 550, end: 550 }]) });
  expect([AT(20), AT(24 + 10)].map(at => atWork(alone, at))).toEqual(["work", null]);
});

test("somebody on leave is not at work", () => {
  expect(atWork(day(DAY, { off_work: "ANNUAL_LEAVE" }), AT(10))).toBeNull();
  expect(atWork(day(DAY, { off_work: "LEAVE_OF_ABSENCE" }), AT(10))).toBeNull();
  // Half a day off: at work in the other half only, unless the record says otherwise.
  const at = [AT(9), AT(13, 59), AT(14), AT(17, 59)];
  expect(at.map(m => atWork(day(DAY, { half_leave: ["AM"] }), m))).toEqual([null, null, "work", "work"]);
  expect(at.map(m => atWork(day(DAY, { half_leave: ["PM"] }), m))).toEqual(["work", "work", null, null]);
  expect(atWork(day(DAY, { half_leave: ["PM"], entry: entry("TIMES", [{ start: 540, end: 960 }]) }), AT(15))).toBe("work");
});

const row = (id: string, d: S["AttendanceDay"]): S["AttendanceBoardRow"] => ({ employee_id: id, name: id, own: false, month_state: { state: "OPEN" }, day: d });
const group = (workplace_id: string | null, name: string, rows: S["AttendanceBoardRow"][]) => ({ workplace_id: workplace_id ?? undefined, name, people: rows.length, normal: 0, no_schedule: 0, hidden: 0, marks: { blocking: 0, decision: 0, info: 0 }, rows });
const board = (...groups: ReturnType<typeof group>[]) => ({ groups });

test("the people at work come by workplace, last night's shift still running included, each person once", () => {
  const today = board(
    group("plant", "Plant", [row("office", day(DAY))]),
    group("plant", "Plant › Crew A", [row("early", day(shift(360, 840))), row("twice", day(shift(300, 700)))]),
    group("shop", "Shop", [row("closer", day(shift(840, 1320)))]),
    group(null, "", [row("nowhere", day(shift(0, 600)))]),
  );
  const yesterday = board(
    group("plant", "Plant › Crew B", [row("night", day(NIGHT)), row("twice", day(NIGHT))]),
    group("shop", "Shop", [row("closer", day(shift(840, 1320)))]),
  );
  const at6 = onDuty(today, yesterday, AT(6));
  expect(at6.map(g => [g.id, g.name, g.people.map(p => [p.row.employee_id, p.unit, p.before])])).toEqual([
    ["plant", "Plant", [["early", "Crew A", false], ["twice", "Crew A", false], ["night", "Crew B", true]]],
    [null, "", [["nowhere", "", false]]],
  ]);
  expect(onDuty(today, yesterday, AT(23, 30))).toEqual([]);
  expect(onDuty(today, yesterday, AT(7)).flatMap(g => g.people.map(p => p.row.employee_id))).toEqual(["early", "twice", "nowhere"]);
});

test("who is away on business or works outside is at no workplace, and is named with the one they come from", () => {
  const away = (kind: S["AttendanceEntryKind"]) => day(DAY, { entry: entry(kind) });
  const today = board(
    group("plant", "Plant", [row("here", day(DAY)), row("trip", away("BUSINESS_TRIP"))]),
    group("shop", "Shop › Hall", [row("outside", away("OUTSIDE_WORK"))]),
  );
  const at = (minute: number) => onDuty(today, board(), minute).map(g => [g.away ?? g.id, g.people.map(p => [p.row.employee_id, p.unit])]);
  expect(at(AT(10))).toEqual([["plant", [["here", ""]]], ["BUSINESS_TRIP", [["trip", "Plant"]]], ["OUTSIDE_WORK", [["outside", "Shop › Hall"]]]]);
  expect(at(AT(18))).toEqual([]);
});

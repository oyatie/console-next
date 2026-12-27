// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { amountOf, bucketsOf, countedChanges, durationOf, hoursBody, lineRefusal, linesOf, overtimeMinutesOf, totals, type Line } from "./buckets";

const line = (id: number, amount: string, flags: Partial<Pick<Line, "overtime" | "night" | "holiday">> = {}): Line =>
  ({ id, amount, overtime: false, night: false, holiday: false, ...flags });

test("an amount is a duration or the times, and only the times bring night minutes", () => {
  expect(["2h", "2:00", "2h30m", "150m"].map(amountOf)).toEqual([
    { minutes: 120, night: null }, { minutes: 120, night: null }, { minutes: 150, night: null }, { minutes: 150, night: null },
  ]);
  expect(amountOf("19-21")).toEqual({ minutes: 120, night: 0 });
  expect(amountOf("19:00~21:00")).toEqual({ minutes: 120, night: 0 });
  // 22:00 to 07:00 the next day, marked with the +: 9 hours, 8 of them between 22:00 and 06:00.
  expect(amountOf("22-07+")).toEqual({ minutes: 540, night: 480 });
  expect(amountOf("21-23")).toEqual({ minutes: 120, night: 60 });
  for (const bad of ["", "abc", "0", "8h+2", "x"]) expect(amountOf(bad)).toBeNull();
  expect(durationOf("30m")).toBe(30);
  expect(durationOf("19-21")).toBeNull();
});

test("a minutes-not-worked field reads a bare number as minutes, and a unit as written", () => {
  expect(["10", "90", " 45 ", "1h", "1h30m", "30m", "1:30"].map(durationOf)).toEqual([10, 90, 45, 60, 90, 30, 90]);
  // Nothing not worked is left blank, never 0; and no day holds more than its 1440 minutes.
  expect(["1.5", "10-11", "abc", "0", "1441", "99999999999999999999"].map(durationOf)).toEqual([null, null, null, null, null, null]);
  expect(durationOf("1440")).toBe(1440);
  const lines = [line(0, "8h")];
  expect(hoursBody({ lines, extras: { break: "10", late: "1h", early: "", away: "5" } })).toEqual({ plain: 480, break: 10, late: 60, away: 5 });
});

test("a range that ends before it starts is refused as the grid refuses it, unless the + marks the next day", () => {
  // 9-6 is the shorthand for 09:00-18:00, never 21 hours across midnight.
  for (const raw of ["9-6", "9-5", "8-5", "22-07"]) {
    expect(amountOf(raw)).toBeNull();
    expect(lineRefusal(raw)).toBe("overnight_without_marker");
  }
  expect(lineRefusal("abc")).toBe("entry_unreadable");
  expect(lineRefusal("9-18")).toBeNull();
});

test("lines become buckets by their chips, and a range splits its night minutes off", () => {
  expect(bucketsOf([line(0, "8h"), line(1, "2h", { overtime: true })])).toEqual({ plain: 480, overtime: 120 });
  expect(bucketsOf([line(0, "14-24", { holiday: true })])).toEqual({ holiday: 480, holiday_night: 120 });
  expect(bucketsOf([line(0, "8h", { holiday: true }), line(1, "2h", { holiday: true, night: true })])).toEqual({ holiday: 480, holiday_night: 120 });
  expect(bucketsOf([line(0, "8h"), line(1, "")])).toEqual({ plain: 480 });
  // Lines with the same chips add up, a duration and a range alike.
  expect(bucketsOf([line(0, "6h"), line(1, "1h30m"), line(2, "19-21", { overtime: true }), line(3, "2h", { overtime: true })])).toEqual({ plain: 450, overtime: 240 });
  expect(bucketsOf([line(0, "8h"), line(1, "nope")])).toBeNull();
});

test("totals count every line carrying a flag, so overtime at night counts as both", () => {
  expect(totals({ plain: 360, overtime: 60, overtime_night: 60, holiday_overtime_night: 30 })).toEqual({ worked: 510, overtime: 150, night: 90, holiday: 30 });
});

test("an entry opens as one line per bucket entered, or one blank plain line", () => {
  expect(linesOf({ plain: 480, holiday_overtime_night: 120 }).map((l) => [l.amount, l.overtime, l.night, l.holiday])).toEqual([["8h", false, false, false], ["2h", true, true, true]]);
  expect(linesOf(undefined)).toEqual([line(0, "")]);
});

test("approved overtime is whole minutes, typed as hours and minutes or hours that make whole minutes, never rounded", () => {
  expect(["1:20", "1.5", "1h20m", "80m"].map(overtimeMinutesOf)).toEqual([80, 90, 80, 80]);
  // 1.3333 hours is 79.998 minutes: refused rather than rounded to 80.
  expect(["1.3333", "0", "", "abc", "18-19"].map(overtimeMinutesOf)).toEqual([null, null, null, null, null]);
});

test("a correction names only the figures the day is counted by that change", () => {
  const day = (worked: number, overtime = 0, night = 0, holiday = 0) => ({ actual_worked_minutes: worked, overtime_minutes: overtime, night_minutes: night, holiday_minutes: holiday });
  // 18-03 with two hours of break: as many hours as before, thirty minutes fewer of them at night.
  expect(countedChanges(day(420, 0, 240), day(420, 0, 210))).toEqual([{ key: "night", before: 240, after: 210 }]);
  expect(countedChanges(day(540, 60), day(480))).toEqual([{ key: "worked", before: 540, after: 480 }, { key: "overtime", before: 60, after: 0 }]);
  expect(countedChanges(day(480, 0, 0, 480), day(480))).toEqual([{ key: "holiday", before: 480, after: 0 }]);
  expect(countedChanges(day(480), day(480))).toEqual([]);
});

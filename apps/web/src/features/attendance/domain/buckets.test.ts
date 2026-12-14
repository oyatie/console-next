// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { amountOf, bucketsOf, durationOf, lineRefusal, linesOf, merged, totals, type Line } from "./buckets";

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
});

test("a range that ends before it starts is refused as the grid refuses it, unless the + marks the next day", () => {
  // 9-6 is the shorthand for 09:00-18:00, never 21 hours across midnight.
  for (const raw of ["9-6", "9-5", "8-5", "22-07"]) {
    expect(amountOf(raw)).toBeNull();
    expect(lineRefusal(raw)).toBe("overnight_without_marker");
  }
  expect(lineRefusal("abc")).toBe("entry_unreadable");
  expect(lineRefusal("9-18")).toBeNull();
  expect(durationOf("19-21")).toBeNull();
});

test("lines become buckets by their chips, and a range splits its night minutes off", () => {
  expect(bucketsOf([line(0, "8h"), line(1, "2h", { overtime: true })])).toEqual({ plain: 480, overtime: 120 });
  expect(bucketsOf([line(0, "14-24", { holiday: true })])).toEqual({ holiday: 480, holiday_night: 120 });
  expect(bucketsOf([line(0, "8h", { holiday: true }), line(1, "2h", { holiday: true, night: true })])).toEqual({ holiday: 480, holiday_night: 120 });
  expect(bucketsOf([line(0, "8h"), line(1, "")])).toEqual({ plain: 480 });
  expect(bucketsOf([line(0, "8h"), line(1, "nope")])).toBeNull();
});

test("totals count every line carrying a flag, so overtime at night counts as both", () => {
  expect(totals({ plain: 360, overtime: 60, overtime_night: 60, holiday_overtime_night: 30 })).toEqual({ worked: 510, overtime: 150, night: 90, holiday: 30 });
});

test("lines with the same chips merge into one, and a range keeps its own line", () => {
  const out = merged([line(0, "6h"), line(1, "2h", { overtime: true }), line(2, "1h30m"), line(3, "19-21", { overtime: true })]);
  expect(out.map((l) => [l.id, l.amount, l.overtime])).toEqual([[0, "7h30m", false], [1, "2h", true], [3, "19-21", true]]);
});

test("an entry opens as one line per bucket entered, or one blank plain line", () => {
  expect(linesOf({ plain: 480, holiday_overtime_night: 120 }).map((l) => [l.amount, l.overtime, l.night, l.holiday])).toEqual([["8h", false, false, false], ["2h", true, true, true]]);
  expect(linesOf(undefined)).toEqual([line(0, "")]);
});

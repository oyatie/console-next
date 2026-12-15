import { expect, test } from "vitest";
import { cellShape, declaredText, hours, withoutBreaks, scheduledSpans } from "./day";
import { parseDraft } from "./grammar";

test("recorded work outside the shift stays on the recognised bar", () => {
  const plan = scheduledSpans({ start: 480, end: 1020, breaks: [{ start: 720, end: 780 }] });
  expect(plan).toEqual([{ start: 480, end: 720 }, { start: 780, end: 1020 }]);
  expect(withoutBreaks([{ start: 472, end: 1150 }], [{ start: 720, end: 780 }])).toEqual([{ start: 472, end: 720 }, { start: 780, end: 1150 }]);
  expect(withoutBreaks([{ start: 490, end: 600 }], [])).toEqual([{ start: 490, end: 600 }]);
  expect(withoutBreaks([{ start: 720, end: 780 }], [{ start: 700, end: 800 }])).toEqual([]);
  expect(withoutBreaks([{ start: 700, end: 900 }], [{ start: 720, end: 800 }, { start: 780, end: 850 }])).toEqual([{ start: 700, end: 720 }, { start: 850, end: 900 }]);
});

test("a grid cell prints whole hours, h:mm, a code, a rest day or nothing", () => {
  expect(hours(480)).toBe("8");
  expect(hours(459)).toBe("7:39");
  expect(cellShape({ plan_kind: "WORK", entry_kind: "TIMES", recognised: 480 })).toEqual({ kind: "hours", text: "8" });
  expect(cellShape({ plan_kind: "WORK", entry_kind: "ABSENT", recognised: 0 })).toEqual({ kind: "code", code: "ABSENT" });
  expect(cellShape({ plan_kind: "WEEKLY_HOLIDAY", recognised: 0 })).toEqual({ kind: "code", code: "REST" });
  expect(cellShape({ plan_kind: "WORK", recognised: 0 })).toEqual({ kind: "empty" });
});

test("a work day of annual leave prints the leave code; a record made on it still prints the record", () => {
  expect(cellShape({ plan_kind: "WORK", recognised: 0, off_work: "ANNUAL_LEAVE" })).toEqual({ kind: "code", code: "ANNUAL_LEAVE" });
  expect(cellShape({ plan_kind: "WORK", entry_kind: "TIMES", recognised: 480, off_work: "ANNUAL_LEAVE" })).toEqual({ kind: "hours", text: "8" });
  // The board draws no mark for a leave of absence, so its day stays blank.
  expect(cellShape({ plan_kind: "WORK", recognised: 0, off_work: "LEAVE_OF_ABSENCE" })).toEqual({ kind: "empty" });
});

test("hours without clock times print as they can be typed back", () => {
  // Holiday hours print as plain hours; only the overtime buckets go after the +.
  const d = (plain: number, overtime = 0, holiday = 0) => ({ plain, overtime, holiday });
  expect(declaredText(d(480))).toBe("8h");
  expect(declaredText(d(480, 120))).toBe("8h+2");
  expect(declaredText(d(510, 90))).toBe("8h30m+1h30m");
  expect(declaredText(d(0, 60, 300))).toBe("5h+1");
  expect(declaredText(d(0, 30))).toBe("+30m");
  expect(declaredText(d(0, 120))).toBe("+2");
  expect(declaredText(d(30))).toBe("30m");
  // Every printed form reads back, with hours entry released, as the minutes it came from.
  for (const day of [d(480), d(480, 120), d(510, 90), d(0, 60, 300), d(0, 30), d(0, 120), d(30), d(45, 15)]) {
    const read = parseDraft(declaredText(day), undefined, false, { kind: "WORK", hours: true });
    expect(read.ok && read.entry.kind === "DECLARED" ? [read.entry.work ?? 0, read.entry.overtime] : read, declaredText(day)).toEqual([day.plain + day.holiday, day.overtime]);
  }
  expect(cellShape({ plan_kind: "NO_SCHEDULE", entry_kind: "DECLARED", recognised: 600, declared: d(480, 120) })).toEqual({ kind: "hours", text: "8h+2" });
});

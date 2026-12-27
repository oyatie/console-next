// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { valueOf } from "./entry-value";

const times = (...segments: [number, number][]) => ({ kind: "TIMES", segments: segments.map(([start, end]) => ({ start, end })) });

test("a saved day opens with the text that reads back as the same day", () => {
  expect(valueOf(times([540, 1080]))).toBe("09:00-18:00");
  // The break the day had stays with it when only the end is changed.
  expect(valueOf({ ...times([540, 1080]), break_minutes: 0 })).toBe("09:00-18:00/0");
  expect(valueOf({ ...times([1320, 1860]), break_minutes: 60 })).toBe("22:00-07:00+/60");
  expect(valueOf({ ...times([540, 1080]), break_minutes: 5 })).toMatch(/^09:00-18:00 .0:05$/u);
  // One the save added does not: the new times get the break that is due then.
  expect(valueOf({ ...times([540, 780]), break_minutes: 30, break_added: true })).toBe("09:00-13:00");
  expect(valueOf(times([472, 1932]))).toBe("07:52-08:12+");
  expect(valueOf(times([540, 1440]))).toBe("09:00-24:00");
  expect(valueOf(times([1320, 1560], [1620, 1860]))).toBe("22:00-02:00+,03:00-07:00+");
  expect(valueOf({ kind: "CLOCK_IN_ONLY", segments: [{ start: 472, end: 472 }] })).toBe("07:52-");
});

test("a day with no such text opens empty", () => {
  expect(valueOf(times([540, 720], [2190, 2220]))).toBe("");
  expect(valueOf(times([540, 2880]))).toBe("");
  expect(valueOf({ kind: "ABSENT", segments: [] })).toBe("");
});

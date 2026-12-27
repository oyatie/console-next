// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { GridRow } from "../api";
import { cellValue } from "./cell-value";
import { parseEntry } from "./grammar";

const cell = (over: Partial<GridRow["cells"][number]>) => ({ date: "2026-12-01", plan_kind: "WORK", recognised: 480, unrecognised: 0, not_worked: 0, ...over }) as GridRow["cells"][number];

test("a saved square opens with a text that reads back as what is saved", () => {
  expect(cellValue(cell({ entry_kind: "TIMES", segments: [{ start: 540, end: 1080 }] }))).toBe("09:00-18:00");
  expect(cellValue(cell({ entry_kind: "CLOCK_IN_ONLY", segments: [{ start: 472, end: 472 }] }))).toBe("07:52-");
  expect(cellValue(cell({ entry_kind: "DECLARED", declared: { plain: 480, overtime: 120 } }))).toBe("8h+2");
  for (const entry_kind of ["ABSENT", "OUTSIDE_WORK", "BUSINESS_TRIP"] as const) {
    expect(parseEntry(cellValue(cell({ entry_kind })))).toEqual({ ok: true, entry: { kind: entry_kind } });
  }
});

test("a square with nothing saved, or whose text would say less than what is saved, opens empty", () => {
  expect(cellValue(cell({}))).toBe("");
  expect(cellValue(cell({ entry_kind: "VOID" }))).toBe("");
  expect(cellValue(cell({ entry_kind: "TIMES", segments: [{ start: 540, end: 720 }, { start: 2190, end: 2220 }] }))).toBe("");
  // Overtime alone reads as more than the schedule, and a night share or a holiday is not in the text at all.
  for (const declared of [{ overtime: 120 }, { plain: 420, night: 60 }, { holiday: 480 }]) expect(cellValue(cell({ entry_kind: "DECLARED", declared }))).toBe("");
});

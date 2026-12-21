// SPDX-License-Identifier: LicenseRef-Proprietary
import { describe, expect, it } from "vitest";
import { lastMonth, monthPeriod, periodMissing } from "./period";
import type { ImportPreview } from "./contract";

describe("import pay period", () => {
  it("defaults to the month before, across a year and a leap February", () => {
    expect(lastMonth("2026-12-21")).toEqual({ start: "2026-11-01", end: "2026-11-30" });
    expect(lastMonth("2027-01-05")).toEqual({ start: "2026-12-01", end: "2026-12-31" });
    expect(lastMonth("2028-03-01")).toEqual({ start: "2028-02-01", end: "2028-02-29" });
    expect(monthPeriod("2027-02")).toEqual({ start: "2027-02-01", end: "2027-02-28" });
  });
  it("asks for a period only when the server left days and hours out for want of one", () => {
    const withNotes = (notes: unknown) => ({ mapping_profile: { notes } }) as unknown as ImportPreview;
    expect(periodMissing(withNotes([{ reason: "work_period_missing", blocking: false }]))).toBe(true);
    expect(periodMissing(withNotes([{ reason: "sheet_needs_mapping" }]))).toBe(false);
    expect(periodMissing(withNotes(undefined))).toBe(false);
    expect(periodMissing({ mapping_profile: null } as unknown as ImportPreview)).toBe(false);
  });
});

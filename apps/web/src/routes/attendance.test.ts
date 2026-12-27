// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { attendanceRoutes } from "./attendance";

const validate = attendanceRoutes[0]!.options.validateSearch as (search: Record<string, unknown>) => { tab?: string; date?: string; at?: string; month?: string; wp?: string };
test.each(["day", "month", "week", "leave", "schedule", "issues", "close", "overtime"])("attendance accepts the %s URL view and preserves coordinates", tab => {
  expect(validate({ tab, date: "2026-10-04", month: "2026-09", wp: "workplace" })).toMatchObject({ tab, date: "2026-10-04", month: "2026-09", wp: "workplace" });
});
test.each([undefined, "unknown"])("attendance falls back to month for %s", tab => {
  expect(validate({ tab }).tab ?? "month").toBe("month");
});

test("attendance preserves mark filters for server validation and drops non-strings", () => {
  expect(validate({ tab: "day", mark: "MISSING_OUT", wp: "workplace" })).toMatchObject({ mark: "MISSING_OUT", wp: "workplace" });
  expect(validate({ mark: ["MISSING_OUT"] })).not.toMatchObject({ mark: ["MISSING_OUT"] });
});

test("attendance keeps a time of day and drops anything else", () => {
  expect(validate({ tab: "day", at: "23:30" })).toMatchObject({ at: "23:30" });
  for (const at of ["24:00", "9:30", "23:60", 930]) expect(validate({ tab: "day", at }).at).toBeUndefined();
});

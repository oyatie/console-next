// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { daysByMonth } from "./days-by-month";

test("days are entered month by month, and a run over a month's end is two", () => {
  expect(daysByMonth([{ from: "2027-01-28", to: "2027-01-29" }, { from: "2026-12-30", to: "2027-01-04" }, { from: "2027-01-12", to: "2027-01-12" }])).toEqual([
    { month: "2026-12", from: "2026-12-30", to: "2026-12-31" },
    { month: "2027-01", from: "2027-01-01", to: "2027-01-29" },
  ]);
  expect(daysByMonth([])).toEqual([]);
});

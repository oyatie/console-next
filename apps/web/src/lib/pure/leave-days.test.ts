// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { formatLeaveDays, leaveDaysText, parseLeaveUnits } from "./leave-days";

test("leave days are exact micro-days from the server's decimal strings, never a rounded float", () => {
  expect(["15.000000", "5.500000", "10.125000", "1.005000", "0.000001", "-1.500000"].map(parseLeaveUnits)).toEqual([
    15_000_000, 5_500_000, 10_125_000, 1_005_000, 1, -1_500_000,
  ]);
  expect([null, undefined, "", "   ", "1.2345678", "1e3", "abc"].map(parseLeaveUnits)).toEqual([null, null, null, null, null, null, null]);
  expect([15_000_000, 8_500_000, 10_125_000, 1_005_000, 1, -500_000, 0].map(formatLeaveDays)).toEqual([
    "15", "8.5", "10.125", "1.005", "0.000001", "-0.5", "0",
  ]);
  // A balance less a request, in integers: 10.125 - 0.5 is 9.625, not 9.63.
  expect(formatLeaveDays(10_125_000 - 500_000)).toBe("9.625");
  expect([leaveDaysText("15.000000"), leaveDaysText(null)]).toEqual(["15", null]);
});

test("a stored leave decimal reads exactly however many whole days it holds, past the safe range of micro-day arithmetic", () => {
  expect(["9999999999.999999", "9.500000", "-0.250000", "0.000000", "007.100000"].map(leaveDaysText)).toEqual(["9999999999.999999", "9.5", "-0.25", "0", "7.1"]);
  expect(["1.2345678", "1e3", "", null].map(leaveDaysText)).toEqual([null, null, null, null]);
});

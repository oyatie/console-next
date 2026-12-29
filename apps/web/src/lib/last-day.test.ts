// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { lastDay } from "./last-day";

test("a period that ends at Korean midnight ends with the day before, on any machine", () => {
  const end = "2027-03-01T00:00:00+09:00";
  expect(lastDay(end)).toBe(lastDay("2027-02-28T12:00:00+09:00"));
  expect(lastDay(Date.parse(end))).toBe(lastDay(end));
});

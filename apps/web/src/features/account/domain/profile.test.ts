// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import { payslipMonthSource } from "./profile";

test("a payslip is listed under the month worked, whichever month its run is named after", () => {
  const december = { attribution_month: "2027-01", period_end: "2026-12-31" };
  expect(payslipMonthSource({ title: "", payslip_meta: december })).toBe("2026-12");
  expect(payslipMonthSource({ title: "", payslip_meta: { attribution_month: "2027-01" } })).toBe("2027-01");
  expect(payslipMonthSource({ title: "Payslip 2026-07", payslip_meta: null })).toBe("2026-07");
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { parsePayslipPayload } from "./domain/payslip";
import { presentDeductionRows, presentEarningRows } from "./present";

beforeAll(() => loadCatalog("ko"));

test("the payslip names the retro item and a settlement refund in the reader's language", () => {
  const payload = parsePayslipPayload({
    gross_won: 3_700_000, total_deductions_won: 197_050, net_won: 3_502_950,
    base_pay_won: 3_000_000, meal_allowance_won: 200_000, retro_adjustment_won: 500_000,
    deductions: [
      { code: "NATIONAL_PENSION", label_ko: "NATIONAL_PENSION", amount_won: 200_000 },
      { code: "PROVISIONAL_SETTLEMENT", label_ko: "PROVISIONAL_SETTLEMENT", amount_won: -2_950 },
    ],
  })!;
  const earnings = presentEarningRows(payload);
  expect(earnings.map((row) => row.label)).toEqual([
    t("payslip.item.basePay"), t("payslip.item.mealAllowance"), t("payslip.item.retroAdjustment"),
  ]);
  expect(earnings.reduce((sum, row) => sum + row.numericValue, 0)).toBe(payload.grossWon);

  const deductions = presentDeductionRows(payload);
  const settlement = deductions.find((row) => row.key.startsWith("PROVISIONAL_SETTLEMENT"))!;
  expect(settlement.label).toBe(t("payslip.deduction.PROVISIONAL_SETTLEMENT"));
  expect(settlement.label).not.toContain("PROVISIONAL_SETTLEMENT");
  expect(settlement.detail).toBe(t("payslip.item.refund"));
  expect(settlement.amount).toBe(fmtNumber(-2_950));
  expect(deductions.reduce((sum, row) => sum + row.numericValue, 0)).toBe(payload.totalDeductionsWon);
});

test("the payslip states overtime in hours and minutes, never a rounded hour count", () => {
  const payload = parsePayslipPayload({
    gross_won: 3_100_000, total_deductions_won: 0, net_won: 3_100_000,
    base_pay_won: 3_000_000, overtime_pay_won: 100_000, overtime_hours: 1.33, overtime_minutes: 80, deductions: [],
  })!;
  const overtime = presentEarningRows(payload).find((row) => row.key === "overtime")!;
  expect(overtime.detail).toBe(t("payslip.item.overtimeTime", { time: t("format.hoursMinutes", { hours: 1, minutes: 20 }) }));
  expect(overtime.detail).not.toContain("1.33");
});

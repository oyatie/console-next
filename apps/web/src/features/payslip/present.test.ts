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
  expect(earnings.reduce((sum, row) => sum + row.numericValue!, 0)).toBe(payload.grossWon);

  const deductions = presentDeductionRows(payload);
  const settlement = deductions.find((row) => row.key.startsWith("PROVISIONAL_SETTLEMENT"))!;
  expect(settlement.label).toBe(t("payslip.deduction.PROVISIONAL_SETTLEMENT"));
  expect(settlement.label).not.toContain("PROVISIONAL_SETTLEMENT");
  expect(settlement.detail).toBe(t("payslip.item.refund"));
  expect(settlement.amount).toBe(fmtNumber(-2_950));
  expect(deductions.reduce((sum, row) => sum + row.numericValue!, 0)).toBe(payload.totalDeductionsWon);
});

test("the payslip states overtime in hours and minutes, never a rounded hour count", () => {
  const payload = parsePayslipPayload({
    gross_won: 3_100_000, total_deductions_won: 0, net_won: 3_100_000,
    base_pay_won: 3_000_000, overtime_pay_won: 100_000, overtime_hours: 1.33, overtime_minutes: 80, deductions: [],
  })!;
  const overtime = presentEarningRows(payload).find((row) => row.key === "overtime")!;
  expect(overtime.detail).toBe(t("payslip.item.overtimeTime", { time: t("format.hoursMinutes", { hours: 1, minutes: 20 }) }));
  expect(overtime.detail).not.toContain("1.33");
  // Without a stated pay the hours stand alone, a dash in place of the amount.
  const unstated = presentEarningRows({ ...payload, overtimePayWon: null }).find((row) => row.key === "overtime")!;
  expect(unstated).toEqual({ key: "overtime", label: t("payslip.item.overtimePay"), detail: overtime.detail, amount: "—", numericValue: undefined });
});

test("issued items stay together after subtotal rounding and include a separate signed adjustment", () => {
  const items = [
    { bucket: "BASE", codes: ["monthly"], amount_won: 1000 },
    { bucket: "PREMIUM", codes: ["night", "special"], amount_won: 30 },
    { bucket: "ALLOWANCE", codes: ["position"], amount_won: 50 },
  ];
  const rows = (earning_items: unknown) => presentEarningRows(parsePayslipPayload({
    gross_won: 1075, retro_adjustment_won: -5, total_deductions_won: 75, net_won: 1000,
    base_pay_won: 1000, overtime_pay_won: 30, meal_allowance_won: 0, earning_items,
  })!);
  expect(rows(items).map(line => [line.detail, line.numericValue])).toEqual([
    ["monthly", 1000], ["night · special", 30], ["position", 50], [undefined, -5],
  ]);
  for (const malformed of [
    null, [], [null], items.slice(0, 2), [...items, { bucket: "BASE", codes: ["monthly"], amount_won: 0 }],
    ...[{ bucket: "OTHER" }, { bucket: "MEAL" }, { codes: ["night"] }, { codes: [] }, { codes: [""] },
      { amount_won: 50.5 }, { amount_won: 51 }, { amount_won: -50 }].map(patch =>
      [items[0], items[1], { ...items[2], ...patch }]),
  ]) {
    expect(rows(malformed)).toEqual([expect.objectContaining({ key: "gross", numericValue: 1075 })]);
  }
});

test("a time adjustment must be covered by its referenced base item before it can appear", () => {
  const time = { bucket: "BASE", codes: ["time"], amount_won: -30, time_offset_for: "regular" };
  const second = { ...time, codes: ["other"], amount_won: -20 };
  const regular = { bucket: "BASE", codes: ["regular"], amount_won: 50 };
  const salary = { bucket: "BASE", codes: ["monthly"], amount_won: 1000 };
  const rows = (earning_items: unknown[]) => presentEarningRows(parsePayslipPayload({
    gross_won: 1000, net_won: 900, total_deductions_won: 100, base_pay_won: 1000,
    overtime_pay_won: 0, meal_allowance_won: 0, earning_items,
  })!);
  const displayed = rows([time, second, regular, salary]);
  expect(displayed[0]).toMatchObject({ label: t("payslip.item.timeOffset"), detail: "time → regular", numericValue: -30 });
  expect(displayed.reduce((n, row) => n + row.numericValue!, 0)).toBe(1000);
  for (const items of [
    [time, second, { ...regular, amount_won: 49 }, { ...salary, amount_won: 1001 }],
    [time, second, regular, { ...salary, time_offset_for: "regular" }],
    [time, second, { ...regular, codes: ["regular", "grouped"] }, salary],
    ...[undefined, null, "", "time", "other", "missing"].map(time_offset_for =>
      [{ ...time, time_offset_for }, second, regular, salary]),
  ]) expect(rows(items)).toEqual([expect.objectContaining({ key: "gross", numericValue: 1000 })]);
});

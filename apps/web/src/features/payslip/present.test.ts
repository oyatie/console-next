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
});

test.each(["en", "ko"] as const)("%s: overtime, night and holiday hours stand beside the premium that names them, or alone where none does", async (locale) => {
  await loadCatalog(locale);
  const rows = (figures: Record<string, unknown>) => presentEarningRows(parsePayslipPayload({
    gross_won: 3_500_000, total_deductions_won: 0, net_won: 3_500_000, deductions: [], overtime_minutes: 600, night_minutes: 90, holiday_minutes: 480, ...figures,
  })!).map(({ label, detail, amount, numericValue }) => [label, detail, amount, numericValue]);
  const time = (hours: number, minutes = 0) => t("format.hoursMinutes", { hours, minutes });
  const hours = [t("payslip.item.overtimeTime", { time: time(10) }), t("payslip.item.nightTime", { time: time(1, 30) }), t("payslip.item.holidayTime", { time: time(8) })];
  const alone = hours.map(label => [label, t("payslip.item.noAmount"), "—", undefined]);
  // An amount that may be for them, only that nothing says so, is not denied.
  const unsaid = hours.map(label => [label, undefined, "—", undefined]);
  const [base, other] = [[t("payslip.item.basePay"), undefined, "3,000,000", 3_000_000], [t("payslip.item.otherAllowance"), undefined, "500,000", 500_000]];
  expect(rows({ base_pay_won: 3_000_000, overtime_pay_won: 500_000 })).toEqual([base, [t("payslip.item.overtimePay"), hours[0], "500,000", 500_000], ...alone.slice(1)]);
  // Nothing for them, whether that is known or may be in other pay, is no amount and no 0.
  expect(rows({ base_pay_won: 3_500_000, overtime_pay_won: 0 })).toEqual([[t("payslip.item.basePay"), undefined, "3,500,000", 3_500_000], ...alone]);
  for (const overtime_pay_won of [null, 0]) expect(rows({ base_pay_won: 3_000_000, overtime_pay_won })).toEqual([base, other, ...alone]);
  expect(rows({})).toEqual([[t("payslip.item.grossFallback"), undefined, "3,500,000", 3_500_000], ...alone]);
  const items = (bucket: string, amount_won = 500_000, codes = ["extra"]) => rows({ base_pay_won: 3_500_000 - amount_won, meal_allowance_won: 0, overtime_pay_won: bucket === "PREMIUM" ? amount_won : 0, earning_items: [
    { bucket: "BASE", codes: ["monthly"], amount_won: 3_500_000 - amount_won }, { bucket, codes, amount_won }] });
  expect(items("PREMIUM").slice(1)).toEqual([[t("payslip.item.premium"), "extra", "500,000", 500_000], ...unsaid]);
  // Overtime never stands beside a night premium, as if that paid it.
  expect(items("PREMIUM", 45_000, ["Night"]).slice(1)).toEqual([[t("payslip.item.premium"), `Night · ${hours[1]}`, "45,000", 45_000], alone[0], alone[2]]);
  expect(items("PREMIUM", 45_000, ["extended", "night"]).slice(1)).toEqual([[t("payslip.item.premium"), `extended · night · ${hours[0]} · ${hours[1]}`, "45,000", 45_000], alone[2]]);
  expect(items("ALLOWANCE").slice(1)).toEqual([[t("payslip.item.allowance"), "extra", "500,000", 500_000], ...alone]);
  expect(items("PREMIUM", 0).slice(1)).toEqual([[t("payslip.item.premium"), "extra", "0", 0], ...alone]);
  // A payslip of an older release has hours alone; one without any such work says nothing of it.
  const older = { overtime_minutes: null, night_minutes: null, holiday_minutes: null, base_pay_won: 3_500_000 };
  expect(rows({ ...older, overtime_hours: 1.5, night_hours: 1.33, holiday_hours: 8 }).slice(1).map(([label]) => label))
    .toEqual([t("payslip.item.overtimeHours", { hours: "1.5" }), t("payslip.item.nightTime", { time: time(1, 20) }), hours[2]]);
  expect(rows({ ...older, overtime_hours: 0, night_minutes: 0 })).toHaveLength(1);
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

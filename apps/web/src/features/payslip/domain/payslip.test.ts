// SPDX-License-Identifier: LicenseRef-Proprietary
import { describe, expect, test } from "vitest";
import type { components } from "@console/api/schema";
import {
  buildEarningLines,
  buildWorkSummary,
  findDocForMonth,
  formatShortMonthDay,
  isKnownDeductionCode,
  parsePayslipPayload,
  payslipMonth,
  payslipYear,
  selectPayslipDoc,
  stepBoundaries,
} from "./payslip";

type InboxDocSummary = components["schemas"]["InboxDocSummary"];

function makeDoc(id: string, month: string, netWon = 3_141_755): InboxDocSummary {
  return {
    id,
    recipient_user_id: "00000000-0000-4000-8000-000000000587",
    kind: "payslip",
    title: `Payslip ${month}-01 ~ ${month}-28`,
    source_kind: "payroll_run",
    source_id: "run-1",
    locked: false,
    confirmed_by: null,
    confirmed_at: null,
    created_at: `${month}-28T00:00:00Z`,
    payslip_meta: {
      attribution_month: month,
      period_start: `${month}-01`,
      period_end: `${month}-28`,
      pay_date: "2026-11-25",
      gross_won: 3_567_000,
      net_won: netWon,
    },
  };
}

describe("payslip domain", () => {
  test("selectPayslipDoc resolves by doc id, month, latest fallback, or empty month", () => {
    const docs = [makeDoc("d-10", "2026-10"), makeDoc("d-08", "2026-08")];
    expect(selectPayslipDoc(docs, {})).toEqual({ active: docs[0], month: "2026-10" });
    expect(selectPayslipDoc(docs, { doc: "d-08" })).toEqual({ active: docs[1], month: "2026-08" });
    expect(selectPayslipDoc(docs, { month: "2026-08" })).toEqual({ active: docs[1], month: "2026-08" });
    expect(selectPayslipDoc(docs, { month: "2026-09" })).toEqual({ active: null, month: "2026-09" });
    expect(selectPayslipDoc([], { month: "2026-10" })).toEqual({ active: null, month: "2026-10" });
    expect(selectPayslipDoc([], { month: "bad" })).toEqual({ active: null, month: null });
  });

  test("stepBoundaries names the oldest and the latest month there is", () => {
    const docs = [makeDoc("d-10", "2026-10"), makeDoc("d-09", "2026-09"), makeDoc("d-08", "2026-08")];
    expect(stepBoundaries(docs)).toEqual({ minMonth: "2026-08", maxMonth: "2026-10", latestDoc: docs[0] });
    expect(stepBoundaries([])).toEqual({ minMonth: null, maxMonth: null, latestDoc: null });
    expect(findDocForMonth(docs, "2026-09")?.id).toBe("d-09");
    expect(findDocForMonth(docs, "2026-07")).toBeNull();
  });

  test("payslipMonth falls back from the period to the run's month, then the title", () => {
    const withTitleOnly = {
      title: "Statement 2026-07-01 ~ 2026-07-31",
      payslip_meta: null,
    };
    expect(payslipMonth(withTitleOnly)).toBe("2026-07");
    expect(payslipMonth({ title: "", payslip_meta: { attribution_month: "2026-08", period_start: "", period_end: "" } })).toBe("2026-08");
    expect(formatShortMonthDay("2026-11-25")).toBe("11-25");
    expect(formatShortMonthDay("invalid")).toBeNull();
  });

  test("pay of December's work is December's, of that year, though its run is named January", () => {
    const january = { attribution_month: "2027-01", period_start: "2026-12-01", period_end: "2026-12-31" };
    expect(payslipMonth({ title: "", payslip_meta: january })).toBe("2026-12");
    expect(payslipYear({ title: "", payslip_meta: january })).toBe("2026");
    expect(payslipYear({ title: "2026-07", payslip_meta: null })).toBe("2026");
    expect(payslipYear({ title: "", payslip_meta: null })).toBeNull();
  });

  test("parsePayslipPayload validates totals, nullable breakdowns, and deduction items", () => {
    expect(parsePayslipPayload(null)).toBeNull();
    expect(parsePayslipPayload({ gross_won: "bad" })).toBeNull();

    const parsed = parsePayslipPayload({
      attribution_month: "2026-10",
      period_start: "2026-10-01",
      period_end: "2026-10-31",
      pay_date: "2026-11-25",
      employee_number: "10587",
      employee_display_name: "Yoon Ha-jun",
      work_days: 18,
      paid_holiday_days: 4,
      overtime_hours: 12,
      leave_used: 0,
      base_pay_won: 3_100_000,
      overtime_pay_won: 267_000,
      meal_allowance_won: 200_000,
      taxable_won: 3_367_000,
      gross_won: 3_567_000,
      deductions: [
        { code: "NATIONAL_PENSION", label_ko: "Pension", amount_won: 151_515 },
        { code: "UNION_DUES", label_ko: "Union dues", amount_won: 10_000 },
        { code: "MALFORMED", amount_won: "oops" },
      ],
      total_deductions_won: 425_245,
      net_won: 3_141_755,
    });
    expect(parsed).not.toBeNull();
    expect(parsed!.deductions).toHaveLength(2);
    expect(isKnownDeductionCode(parsed!.deductions[0]!.code)).toBe(true);
    expect(isKnownDeductionCode(parsed!.deductions[1]!.code)).toBe(false);
    expect(buildEarningLines(parsed!)).toEqual([
      { kind: "base", amountWon: 3_100_000 },
      { kind: "overtime", amountWon: 267_000, overtimeHours: 12 },
      { kind: "meal", amountWon: 200_000 },
    ]);
    expect(buildWorkSummary(parsed!.workDays, parsed!.paidHolidayDays)).toEqual({
      totalDays: 22,
      workedDays: 18,
      paidHolidayDays: 4,
    });
  });

  test("parsePayslipPayload marks exactly the deductions the backend computed from provisional rows", () => {
    // The shape the payroll issuance writes: deduction codes plus provisional_rate_codes.
    const issued = {
      pay_date: "2027-01-25",
      gross_won: 3_000_000,
      deductions: [
        { code: "NATIONAL_PENSION", amount_won: 150_000, source_url: "https://www.law.go.kr/" },
        { code: "HEALTH_INSURANCE", amount_won: 107_850, source_url: "https://www.law.go.kr/" },
        { code: "LONG_TERM_CARE", amount_won: 14_170, source_url: "https://www.law.go.kr/" },
        { code: "EMPLOYMENT_INSURANCE", amount_won: 27_000, source_url: "https://www.law.go.kr/" },
        { code: "INCOME_TAX", amount_won: 74_350, source_url: "https://www.law.go.kr/" },
      ],
      total_deductions_won: 373_370,
      net_won: 2_626_630,
      provisional_rate_codes: ["HEALTH_INSURANCE", "LONG_TERM_CARE", "EMPLOYMENT_INSURANCE"],
    };
    const marked = (payload: unknown) =>
      parsePayslipPayload(payload)!.deductions.filter(d => d.provisional).map(d => d.code);
    expect(marked(issued)).toEqual(["HEALTH_INSURANCE", "LONG_TERM_CARE", "EMPLOYMENT_INSURANCE"]);
    const { provisional_rate_codes: _, ...beforeTheField } = issued;
    expect(marked(beforeTheField)).toEqual([]);
    expect(marked({ ...issued, provisional_rate_codes: "HEALTH_INSURANCE" })).toEqual([]);
  });

  test("legacy payslips without itemized earnings fall back cleanly without fabricating 0s", () => {
    const legacy = parsePayslipPayload({
      gross_won: 3_200_000,
      total_deductions_won: 320_000,
      net_won: 2_880_000,
      deductions: [],
      work_days: 20,
      paid_holiday_days: null,
    });
    expect(legacy).not.toBeNull();
    expect(buildEarningLines(legacy!)).toEqual([
      { kind: "gross_fallback", amountWon: 3_200_000 },
    ]);
    expect(buildWorkSummary(legacy!.workDays, legacy!.paidHolidayDays)).toEqual({
      totalDays: 20,
      workedDays: 20,
      paidHolidayDays: null,
    });
    expect(buildWorkSummary(null, 4)).toBeNull();
  });

  test("parsePayslipPayload rejects negative non-negative monetary fields", () => {
    expect(parsePayslipPayload({ gross_won: -1, total_deductions_won: 0, net_won: 0 })).toBeNull();
    expect(parsePayslipPayload({ gross_won: -100, total_deductions_won: 0, net_won: -100 })).toBeNull();
    expect(parsePayslipPayload({ gross_won: 100_000, total_deductions_won: -1, net_won: 100_000 })).toBeNull();
    expect(parsePayslipPayload({ gross_won: 100_000, total_deductions_won: -100, net_won: 100_000 })).toBeNull();

    const withNegOptionals = parsePayslipPayload({
      gross_won: 3_000_000,
      total_deductions_won: 200_000,
      net_won: 2_800_000,
      base_pay_won: -1,
      overtime_pay_won: -100,
      meal_allowance_won: -1,
      taxable_won: -100,
      deductions: [
        { code: "NATIONAL_PENSION", amount_won: -1 },
        { code: "INCOME_TAX", amount_won: -100 },
        { code: "HEALTH_INSURANCE", amount_won: 100_000 },
      ],
    });
    expect(withNegOptionals).not.toBeNull();
    expect(withNegOptionals!.basePayWon).toBeNull();
    expect(withNegOptionals!.overtimePayWon).toBeNull();
    expect(withNegOptionals!.mealAllowanceWon).toBeNull();
    expect(withNegOptionals!.taxableWon).toBeNull();
    expect(withNegOptionals!.deductions).toEqual([
      { code: "HEALTH_INSURANCE", labelKo: null, amountWon: 100_000, provisional: false },
    ]);
    expect(buildEarningLines(withNegOptionals!)).toEqual([
      { kind: "gross_fallback", amountWon: 3_000_000 },
    ]);
  });

  test("a retro item is itemized, the unitemized rest of gross is its own other-allowance line, and items above gross show gross alone", () => {
    const parsed = parsePayslipPayload({
      gross_won: 3_700_000, total_deductions_won: 0, net_won: 3_700_000, deductions: [],
      base_pay_won: 3_000_000, overtime_pay_won: 0, meal_allowance_won: 200_000, retro_adjustment_won: 500_000,
    });
    expect(buildEarningLines(parsed!)).toEqual([
      { kind: "base", amountWon: 3_000_000 },
      { kind: "meal", amountWon: 200_000 },
      { kind: "retro", amountWon: 500_000 },
    ]);

    // Gross above the items: the rest is other pay the server did not itemize, and the lines still add up to gross.
    const withOther = parsePayslipPayload({
      gross_won: 3_500_000, total_deductions_won: 0, net_won: 3_500_000, deductions: [],
      base_pay_won: 3_000_000, meal_allowance_won: 200_000,
    });
    expect(buildEarningLines(withOther!)).toEqual([
      { kind: "base", amountWon: 3_000_000 },
      { kind: "meal", amountWon: 200_000 },
      { kind: "other", amountWon: 300_000 },
    ]);
    // A server-sent remainder is used only when it is that same remainder.
    const sent = (other: number) => parsePayslipPayload({
      gross_won: 3_500_000, total_deductions_won: 0, net_won: 3_500_000, deductions: [],
      base_pay_won: 3_000_000, meal_allowance_won: 200_000, other_allowance_won: other,
    });
    expect(buildEarningLines(sent(300_000)!)).toEqual(buildEarningLines(withOther!));
    expect(buildEarningLines(sent(250_000)!)).toEqual([{ kind: "gross_fallback", amountWon: 3_500_000 }]);
    // Items above gross explain nothing: gross alone.
    const over = parsePayslipPayload({ gross_won: 2_800_000, total_deductions_won: 0, net_won: 2_800_000, deductions: [], base_pay_won: 3_000_000 });
    expect(buildEarningLines(over!)).toEqual([{ kind: "gross_fallback", amountWon: 2_800_000 }]);

    const reduced = parsePayslipPayload({
      gross_won: 2_900_000, total_deductions_won: 0, net_won: 2_900_000, deductions: [],
      base_pay_won: 3_000_000, retro_adjustment_won: -100_000,
    });
    expect(buildEarningLines(reduced!)).toEqual([
      { kind: "base", amountWon: 3_000_000 },
      { kind: "retro", amountWon: -100_000 },
    ]);
  });

  test("overtime hours are stated whenever there are any, and their pay only where the payslip knows it", () => {
    const issued = (figures: Record<string, unknown>) => buildEarningLines(parsePayslipPayload({
      gross_won: 3_500_000, total_deductions_won: 0, net_won: 3_500_000, deductions: [], overtime_minutes: 600, overtime_hours: 10, ...figures,
    })!);
    const hours = { kind: "overtime", amountWon: null, overtimeHours: 10, overtimeMinutes: 600 };
    const base = { kind: "base", amountWon: 3_000_000 }, other = { kind: "other", amountWon: 500_000 };
    expect(issued({})).toEqual([{ kind: "gross_fallback", amountWon: 3_500_000 }, hours]);
    // Zero beside other pay may be in that pay.
    for (const overtime_pay_won of [null, 0]) expect(issued({ base_pay_won: 3_000_000, overtime_pay_won })).toEqual([base, other, hours]);
    expect(issued({ base_pay_won: 3_500_000, overtime_pay_won: 0 })).toEqual([{ kind: "base", amountWon: 3_500_000 }, { ...hours, amountWon: 0 }]);
    expect(issued({ base_pay_won: 3_000_000, overtime_pay_won: 500_000 })).toEqual([base, { ...hours, amountWon: 500_000 }]);
    const items = (bucket: string) => issued({ base_pay_won: 3_000_000, meal_allowance_won: 0, overtime_pay_won: bucket === "PREMIUM" ? 500_000 : 0, earning_items: [
      { bucket: "BASE", codes: ["monthly"], amount_won: 3_000_000 }, { bucket, codes: ["overtime"], amount_won: 500_000 }] });
    expect(items("PREMIUM")).toMatchObject([{ bucket: "BASE" }, { bucket: "PREMIUM", overtimeMinutes: 600 }]);
    expect(items("ALLOWANCE")).toMatchObject([{ bucket: "BASE" }, { bucket: "ALLOWANCE" }, hours]);
    expect(issued({ overtime_minutes: 0, overtime_hours: 0, base_pay_won: 3_000_000 })).toEqual([base, other]);
  });

  test("a provisional settlement keeps its sign so a refund still counts toward total deductions", () => {
    const refund = parsePayslipPayload({
      gross_won: 3_000_000, total_deductions_won: 197_050, net_won: 2_802_950,
      deductions: [
        { code: "NATIONAL_PENSION", label_ko: "NATIONAL_PENSION", amount_won: 200_000 },
        { code: "PROVISIONAL_SETTLEMENT", label_ko: "PROVISIONAL_SETTLEMENT", amount_won: -2_950 },
        { code: "INCOME_TAX", amount_won: -10 },
      ],
    });
    expect(refund!.deductions).toEqual([
      { code: "NATIONAL_PENSION", labelKo: "NATIONAL_PENSION", amountWon: 200_000, provisional: false },
      { code: "PROVISIONAL_SETTLEMENT", labelKo: "PROVISIONAL_SETTLEMENT", amountWon: -2_950, provisional: false },
    ]);
    expect(refund!.deductions.reduce((sum, item) => sum + item.amountWon, 0)).toBe(refund!.totalDeductionsWon);
    expect(isKnownDeductionCode("PROVISIONAL_SETTLEMENT")).toBe(true);
  });
});

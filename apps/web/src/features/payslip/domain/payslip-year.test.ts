// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test } from "vitest";
import type { components } from "@console/api/schema";
import { issuedOn, payslipOfYear, payslipYearRows, payslipYearSteps, payslipYearTotals } from "./payslip-year";

type Doc = components["schemas"]["InboxDocSummary"];
type Meta = NonNullable<Doc["payslip_meta"]>;

const slip = (id: string, month: string, meta: Partial<Meta> = {}): Doc => ({
  id,
  recipient_user_id: "u1",
  kind: "payslip",
  title: `Payslip ${month}`,
  locked: false,
  created_at: `${month}-28T00:00:00Z`,
  payslip_meta: {
    attribution_month: month, period_start: `${month}-01`, period_end: `${month}-28`, pay_date: `${month}-25`,
    gross_won: 1_000_000, total_deductions_won: 100_000, net_won: 900_000,
    work_days: 19, paid_holiday_days: 2, overtime_minutes: 485,
    ...meta,
  },
} as Doc);

test("a year lists its own months, newest first, with worked days and paid holidays together", () => {
  const rows = payslipYearRows([slip("a", "2026-01"), slip("b", "2026-10"), slip("c", "2025-12")], "2026");
  expect(rows.map(row => row.month)).toEqual(["2026-10", "2026-01"]);
  expect(rows[0]).toMatchObject({ workDays: 21, overtimeMinutes: 485, deductionsWon: 100_000 });
});

test("two payslips of one month are both listed and both counted", () => {
  const rows = payslipYearRows([slip("bonus", "2026-03", { gross_won: 500_000 }), slip("regular", "2026-03")], "2026");
  expect(rows.map(row => row.doc.id)).toEqual(["bonus", "regular"]);
  expect(payslipYearTotals(rows).grossWon).toBe(1_500_000);
});

test("part days add up exactly", () => {
  const rows = payslipYearRows(
    ["01", "02", "03"].map(month => slip(month, `2026-${month}`, { work_days: 0.1, paid_holiday_days: null, gross_won: 4_000_000_000 })),
    "2026",
  );
  expect(payslipYearTotals(rows)).toMatchObject({ workDays: 0.3, overtimeMinutes: 1455, grossWon: 12_000_000_000 });
});

test("a figure one payslip leaves out has no total, and the others keep theirs", () => {
  const rows = payslipYearRows([slip("a", "2026-01"), slip("b", "2026-02", { overtime_minutes: null })], "2026");
  expect(rows[0]!.overtimeMinutes).toBeNull();
  expect(payslipYearTotals(rows)).toMatchObject({ overtimeMinutes: null, netWon: 1_800_000 });
  expect(payslipYearTotals([]).netWon).toBeNull();
});

test("a step passes over years without a payslip and stops at the ends", () => {
  const items = [slip("new", "2026-02"), slip("mid", "2023-11"), slip("mid-early", "2023-01"), slip("old", "2020-05")];
  expect(payslipYearSteps(items, "2023")).toMatchObject({ earlier: { id: "old" }, later: { id: "new" } });
  expect(payslipYearSteps(items, "2026")).toMatchObject({ earlier: { id: "mid" }, later: null });
  expect(payslipYearSteps(items, "2020")).toMatchObject({ earlier: null, later: { id: "mid" } });
});

test("any year can be chosen: one without a payslip gives the next one in the same direction", () => {
  const items = [slip("new", "2026-02"), slip("mid", "2023-11"), slip("old", "2020-05")];
  expect(payslipYearSteps(items, "2023")).toMatchObject({ oldestYear: "2020", newestYear: "2026" });
  expect(payslipOfYear(items, "2026", "2020")?.id).toBe("old");
  expect(payslipOfYear(items, "2026", "2022")?.id).toBe("old");
  expect(payslipOfYear(items, "2020", "2023")?.id).toBe("mid");
  expect(payslipOfYear(items, "2020", "2024")?.id).toBe("new");
});

test("December's work paid in January is counted in the year it was done, as the yearly withholding counts it", () => {
  const paidInJanuary = slip("arrears", "2027-01", { period_start: "2026-12-01", period_end: "2026-12-31" });
  const items = [slip("next", "2027-02", { period_start: "2027-01-01", period_end: "2027-01-31" }), paidInJanuary, slip("before", "2026-12")];
  expect(payslipYearRows(items, "2026").map(row => row.doc.id)).toEqual(["arrears", "before"]);
  expect(payslipYearRows(items, "2027").map(row => row.doc.id)).toEqual(["next"]);
  expect(payslipYearSteps(items, "2026")).toMatchObject({ earlier: null, later: { id: "next" } });
  expect(payslipYearSteps(items, "2027")).toMatchObject({ earlier: { id: "arrears" }, later: null });
});

test("a payslip issued after midnight in Korea is dated that day", () => {
  expect(issuedOn({ ...slip("a", "2026-12"), created_at: "2026-12-31T15:30:00Z" })).toBe("2027-01-01");
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import type { components } from "@console/api/schema";
import { todayKst } from "../../../lib/pure/today";
import { buildWorkSummary, payslipMonth, payslipYear } from "./payslip";

type InboxDocSummary = components["schemas"]["InboxDocSummary"];

/** The Korean calendar day a payslip was issued. */
export const issuedOn = (doc: InboxDocSummary) => todayKst(new Date(doc.created_at));

/** One issued payslip as a row of its year. A figure the payslip does not state is null, never 0. */
export type PayslipYearRow = {
  doc: InboxDocSummary;
  month: string;
  year: string;
  payDate: string | null;
  workDays: number | null;
  overtimeMinutes: number | null;
  grossWon: number | null;
  deductionsWon: number | null;
  netWon: number | null;
};

const FIGURES = ["workDays", "overtimeMinutes", "grossWon", "deductionsWon", "netWon"] as const;
type PayslipYearTotals = Record<(typeof FIGURES)[number], number | null>;

// The server keeps days to six decimals; whole millionths add up without a float remainder.
const DAY_SCALE = 1_000_000;

function sumStated(values: readonly (number | null)[], scale: number): number | null {
  let sum = 0;
  for (const value of values) {
    if (value === null) return null;
    sum += Math.round(value * scale);
  }
  return values.length > 0 && Number.isSafeInteger(sum) ? sum / scale : null;
}

export function payslipRow(doc: InboxDocSummary): PayslipYearRow | null {
  const month = payslipMonth(doc);
  const year = payslipYear(doc);
  if (!month || !year) return null;
  const meta = doc.payslip_meta;
  return {
    doc,
    month,
    year,
    payDate: meta?.pay_date ?? null,
    workDays: buildWorkSummary(meta?.work_days ?? null, meta?.paid_holiday_days ?? null)?.totalDays ?? null,
    overtimeMinutes: meta?.overtime_minutes ?? null,
    grossWon: meta?.gross_won ?? null,
    deductionsWon: meta?.total_deductions_won ?? null,
    netWon: meta?.net_won ?? null,
  };
}

/** The year's payslips, newest month first; two payslips of one month keep the server's newest-first order. */
export function payslipYearRows(items: readonly InboxDocSummary[], year: string): PayslipYearRow[] {
  return items
    .map(payslipRow)
    .filter((row): row is PayslipYearRow => row !== null && row.year === year)
    .sort((a, b) => b.month.localeCompare(a.month));
}

/** Adds up what every row states. A column that one payslip leaves out has no total: a partial sum would read as whole. */
export function payslipYearTotals(rows: readonly PayslipYearRow[]): PayslipYearTotals {
  return Object.fromEntries(FIGURES.map(key => [key, sumStated(rows.map(row => row[key]), key === "workDays" ? DAY_SCALE : 1)])) as PayslipYearTotals;
}

/** The nearest payslips in the years before and after, so a step never lands on a year without any. */
export function payslipYearSteps(items: readonly InboxDocSummary[], year: string) {
  const rows = items.map(payslipRow).filter((row): row is PayslipYearRow => row !== null);
  const newest = (found: PayslipYearRow[]) => found.sort((a, b) => b.month.localeCompare(a.month))[0]?.doc ?? null;
  const later = rows.filter(row => row.year > year).map(row => row.year).sort()[0];
  return {
    earlier: newest(rows.filter(row => row.year < year)),
    later: later ? newest(rows.filter(row => row.year === later)) : null,
    oldestYear: rows.map(row => row.year).sort()[0],
    newestYear: rows.map(row => row.year).sort().at(-1),
  };
}

/** The payslip a move from one year to any other lands on: that year's newest, or the next one in the same direction. */
export function payslipOfYear(items: readonly InboxDocSummary[], from: string, to: string): InboxDocSummary | null {
  return to < from ? payslipYearSteps(items, String(Number(to) + 1)).earlier : payslipYearSteps(items, String(Number(to) - 1)).later;
}

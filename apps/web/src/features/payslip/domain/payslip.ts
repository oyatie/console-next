// SPDX-License-Identifier: LicenseRef-Proprietary
import { kstDayIso } from "../../../lib/pure/kst-day";
import { readEarningItems, type IssuedEarning } from "./earning-items";
import type { components } from "@console/api/schema";

type InboxDocSummary = components["schemas"]["InboxDocSummary"];

const KNOWN_DEDUCTION_CODES = [
  "NATIONAL_PENSION",
  "HEALTH_INSURANCE",
  "LONG_TERM_CARE",
  "EMPLOYMENT_INSURANCE",
  "INCOME_TAX",
  "LOCAL_INCOME_TAX",
  "PROVISIONAL_SETTLEMENT",
] as const;
// Positive recovers an underpaid provisional premium, negative refunds it: the only signed deduction.
const SIGNED_DEDUCTION_CODES = new Set<string>(["PROVISIONAL_SETTLEMENT"]);

export type KnownDeductionCode = (typeof KNOWN_DEDUCTION_CODES)[number];

const KNOWN_DEDUCTION_SET = new Set<string>(KNOWN_DEDUCTION_CODES);
const MONTH_RE = /^\d{4}-(0[1-9]|1[0-2])$/;
const DATE_RE = /^\d{4}-(0[1-9]|1[0-2])-(0[1-9]|[12]\d|3[01])$/;

type PayslipDeduction = {
  code: string;
  labelKo: string | null;
  amountWon: number;
  /** Computed from a statutory rate carried forward until its change is promulgated. */
  provisional: boolean;
};

export type PayslipPayload = {
  attributionMonth: string | null;
  periodStart: string | null;
  periodEnd: string | null;
  payDate: string | null;
  employeeNumber: string | null;
  employeeDisplayName: string | null;
  employeeCompany: string | null;
  orgUnit: string | null;
  position: string | null;
  /** Whether a pay account was on file at issue; null when the payslip does not say. */
  bankRegistered: boolean | null;
  workDays: number | null;
  paidHolidayDays: number | null;
  overtimeHours: number | null;
  /** Exact overtime in whole minutes; null on payslips issued before it was stated. */
  overtimeMinutes: number | null;
  leaveUsed: number | null;
  earningItems?: IssuedEarning[] | null;
  basePayWon: number | null;
  overtimePayWon: number | null;
  mealAllowanceWon: number | null;
  retroAdjustmentWon: number | null;
  /** Gross less the itemized earnings, when the server sent it. */
  otherAllowanceWon: number | null;
  taxableWon: number | null;
  grossWon: number;
  deductions: PayslipDeduction[];
  totalDeductionsWon: number;
  netWon: number;
};

type EarningLine =
  | (IssuedEarning & { overtimeHours?: number | null; overtimeMinutes?: number | null })
  | { kind: "base"; amountWon: number }
  /** No amount: the payslip states the hours, not what of its pay is for them. */
  | { kind: "overtime"; amountWon: number | null; overtimeHours: number | null; overtimeMinutes?: number | null }
  | { kind: "meal"; amountWon: number }
  | { kind: "retro"; amountWon: number }
  | { kind: "other"; amountWon: number }
  | { kind: "gross_fallback"; amountWon: number };

type WorkSummary = {
  totalDays: number;
  workedDays: number;
  paidHolidayDays: number | null;
};

export function isKnownDeductionCode(code: string): code is KnownDeductionCode {
  return KNOWN_DEDUCTION_SET.has(code);
}

function isValidMonth(value: unknown): value is string {
  return typeof value === "string" && MONTH_RE.test(value);
}

export function formatShortMonthDay(isoDate: string | null | undefined): string | null {
  if (typeof isoDate !== "string" || !DATE_RE.test(isoDate)) return null;
  return isoDate.slice(5, 10);
}

/** The month worked, which the base period ends in, whichever month the run is named after or paid in. */
export function payslipMonth(doc: Pick<InboxDocSummary, "title" | "payslip_meta">): string | null {
  const meta = doc.payslip_meta;
  const endMonth = meta?.period_end?.slice(0, 7);
  if (isValidMonth(endMonth)) return endMonth;
  if (isValidMonth(meta?.attribution_month)) return meta.attribution_month;
  const match = /\d{4}-(?:0[1-9]|1[0-2])/.exec(doc.title);
  return match ? match[0] : null;
}

/** The year the wages were earned in. */
export function payslipYear(doc: Pick<InboxDocSummary, "title" | "payslip_meta">): string | null {
  return payslipMonth(doc)?.slice(0, 4) ?? null;
}

export function selectPayslipDoc(
  items: readonly InboxDocSummary[],
  search: { doc?: string; month?: string },
): { active: InboxDocSummary | null; month: string | null } {
  const requestedMonth = isValidMonth(search.month) ? search.month : null;
  if (items.length === 0) {
    return { active: null, month: requestedMonth };
  }
  if (search.doc) {
    const byId = items.find(item => item.id === search.doc);
    if (byId) {
      return { active: byId, month: payslipMonth(byId) ?? requestedMonth };
    }
  }
  if (requestedMonth) {
    const byMonth = items.find(item => payslipMonth(item) === requestedMonth);
    return byMonth ? { active: byMonth, month: requestedMonth } : { active: null, month: requestedMonth };
  }
  const latest = items[0]!;
  const latestMonth = payslipMonth(latest) ?? kstDayIso(latest.created_at)?.slice(0, 7) ?? null;
  return { active: latest, month: latestMonth };
}

export function findDocForMonth(items: readonly InboxDocSummary[], month: string): InboxDocSummary | null {
  if (!isValidMonth(month)) return null;
  return items.find(item => payslipMonth(item) === month) ?? null;
}

export function stepBoundaries(items: readonly InboxDocSummary[]) {
  const months = items
    .map(item => payslipMonth(item))
    .filter((m): m is string => m !== null)
    .sort();
  return { minMonth: months[0] ?? null, maxMonth: months.at(-1) ?? null, latestDoc: items[0] ?? null };
}

function asInt(value: unknown): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) ? value : null;
}

function asNonNegativeInt(value: unknown): number | null {
  return typeof value === "number" && Number.isSafeInteger(value) && value >= 0 ? value : null;
}

function asNonNegativeNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) && value >= 0 ? value : null;
}

function asText(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

export function parsePayslipPayload(raw: unknown): PayslipPayload | null {
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null;
  const obj = raw as Record<string, unknown>;
  const grossWon = asNonNegativeInt(obj.gross_won);
  const totalDeductionsWon = asNonNegativeInt(obj.total_deductions_won);
  const netWon = asInt(obj.net_won);
  if (grossWon === null || totalDeductionsWon === null || netWon === null) return null;

  const deductionsRaw = Array.isArray(obj.deductions) ? obj.deductions : [];
  // Payslips issued before the field existed carry no list: nothing was provisional then.
  const provisionalCodes = new Set(Array.isArray(obj.provisional_rate_codes) ? obj.provisional_rate_codes : []);
  const deductions: PayslipDeduction[] = [];
  for (const entry of deductionsRaw) {
    if (!entry || typeof entry !== "object" || Array.isArray(entry)) continue;
    const item = entry as Record<string, unknown>;
    const code = asText(item.code);
    const amountWon = code && SIGNED_DEDUCTION_CODES.has(code) ? asInt(item.amount_won) : asNonNegativeInt(item.amount_won);
    if (!code || amountWon === null) continue;
    deductions.push({ code, labelKo: asText(item.label_ko), amountWon, provisional: provisionalCodes.has(code) });
  }

  const payload: PayslipPayload = {
    attributionMonth: isValidMonth(obj.attribution_month) ? obj.attribution_month : null,
    periodStart: asText(obj.period_start),
    periodEnd: asText(obj.period_end),
    payDate: asText(obj.pay_date),
    employeeNumber: asText(obj.employee_number),
    employeeDisplayName: asText(obj.employee_display_name),
    employeeCompany: asText(obj.employee_company),
    orgUnit: asText(obj.org_unit),
    position: asText(obj.position),
    bankRegistered: typeof obj.bank_account_registered === "boolean" ? obj.bank_account_registered : null,
    workDays: asNonNegativeNumber(obj.work_days),
    paidHolidayDays: asNonNegativeNumber(obj.paid_holiday_days),
    overtimeHours: asNonNegativeNumber(obj.overtime_hours),
    overtimeMinutes: asNonNegativeInt(obj.overtime_minutes),
    leaveUsed: asNonNegativeNumber(obj.leave_used),
    basePayWon: asNonNegativeInt(obj.base_pay_won),
    overtimePayWon: asNonNegativeInt(obj.overtime_pay_won),
    mealAllowanceWon: asNonNegativeInt(obj.meal_allowance_won),
    // Signed: a retro adjustment can take pay back as well as add it.
    retroAdjustmentWon: asInt(obj.retro_adjustment_won),
    otherAllowanceWon: asNonNegativeInt(obj.other_allowance_won),
    taxableWon: asNonNegativeInt(obj.taxable_won),
    grossWon,
    deductions,
    totalDeductionsWon,
    netWon,
  };
  if ("earning_items" in obj) payload.earningItems = readEarningItems(obj.earning_items, payload);
  return payload;
}

/** A payslip has to state its overtime hours: beside the pay for them, or on a line of their own. */
export function buildEarningLines(payload: PayslipPayload): EarningLine[] {
  const lines = paidLines(payload);
  const { overtimeHours, overtimeMinutes } = payload;
  if (!((overtimeMinutes ?? overtimeHours ?? 0) > 0) || lines.some(line => line.kind === "overtime")) return lines;
  const hours = { overtimeHours, ...(overtimeMinutes !== null ? { overtimeMinutes } : {}) };
  const premium = lines.findIndex(line => line.kind === "issued" && line.bucket === "PREMIUM");
  if (premium >= 0) return lines.map((line, index) => (index === premium && line.kind === "issued" ? { ...line, ...hours } : line));
  // Beside pay of no stated purpose, no overtime pay may as well mean that it is in there.
  const unnamed = lines.some(line => line.kind === "other" || line.kind === "gross_fallback" || (line.kind === "issued" && line.bucket === "ALLOWANCE"));
  return [...lines, { kind: "overtime", amountWon: unnamed ? null : payload.overtimePayWon, ...hours }];
}

function paidLines(payload: PayslipPayload): EarningLine[] {
  if (payload.earningItems === null) return [{ kind: "gross_fallback", amountWon: payload.grossWon }];
  if (payload.earningItems) {
    const lines: EarningLine[] = [...payload.earningItems];
    if (payload.retroAdjustmentWon) lines.push({ kind: "retro", amountWon: payload.retroAdjustmentWon });
    return lines;
  }
  const hasItemized =
    payload.basePayWon !== null || payload.overtimePayWon !== null || payload.mealAllowanceWon !== null;
  if (!hasItemized) {
    return [{ kind: "gross_fallback", amountWon: payload.grossWon }];
  }
  const lines: (EarningLine & { amountWon: number })[] = [];
  if (payload.basePayWon !== null) {
    lines.push({ kind: "base", amountWon: payload.basePayWon });
  }
  if (payload.overtimePayWon) {
    lines.push({
      kind: "overtime",
      amountWon: payload.overtimePayWon,
      overtimeHours: payload.overtimeHours,
      ...(payload.overtimeMinutes !== null ? { overtimeMinutes: payload.overtimeMinutes } : {}),
    });
  }
  if (payload.mealAllowanceWon !== null) {
    lines.push({ kind: "meal", amountWon: payload.mealAllowanceWon });
  }
  if (payload.retroAdjustmentWon) {
    lines.push({ kind: "retro", amountWon: payload.retroAdjustmentWon });
  }
  // The rest of gross is pay the server did not itemize; items above gross, or a sent remainder that disagrees, show gross alone.
  const other = payload.grossWon - lines.reduce((sum, line) => sum + line.amountWon, 0);
  if (other < 0 || (payload.otherAllowanceWon !== null && payload.otherAllowanceWon !== other)) {
    return [{ kind: "gross_fallback", amountWon: payload.grossWon }];
  }
  return other > 0 ? [...lines, { kind: "other", amountWon: other }] : lines;
}

export function buildWorkSummary(
  workDays: number | null,
  paidHolidayDays: number | null,
): WorkSummary | null {
  if (workDays === null || !Number.isFinite(workDays) || workDays < 0) return null;
  const holiday =
    paidHolidayDays !== null && Number.isFinite(paidHolidayDays) && paidHolidayDays > 0
      ? paidHolidayDays
      : null;
  return {
    totalDays: workDays + (holiday ?? 0),
    workedDays: workDays,
    paidHolidayDays: holiday,
  };
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { isMessageId, t, type MessageId } from "@console/i18n";
import { payrollErrorMessageKey } from "./domain/run-lifecycle";
import { fmtDate, fmtMinutes, fmtMonth, fmtNumber } from "@console/i18n/format";
import { ApiError } from "@console/api";
import { codeText } from "../../lib/code-text";
import { legacyPayrollBlockers } from "@console/i18n/payroll-blockers";
import type { PayGroup, PayrollException, PayrollRate, PayrollRates, PayrollRun } from "./api";
import {
  exactPercent,
  type PayrollLineSummary,
  type PayrollRunDetail,
} from "./domain/run-register";
export function fmtWon(won: number): string {
  return t("payroll.employee.won", { amount: fmtNumber(won) });
}

const dayText = (day: number | "LAST_DAY" | "FIRST") => day === "LAST_DAY" ? t("payroll.rule.lastDay") : t("payroll.rule.day", { day: day === "FIRST" ? 1 : day });
export const payDateRule = (rule: PayGroup["pay_date_rule"]) => t("payroll.rule.payDate", { month: t(`payroll.rule.payMonth.${rule.month_offset}`), day: dayText(rule.day), business: t(`payroll.rule.${rule.non_business_day}`) });
export const periodRule = (rule: PayGroup["base_period"]) => t("payroll.rule.period", { month: t(`payroll.rule.periodMonth.${rule.month_offset}`), day: dayText(rule.start_day) });
export const runStatus = (status: PayrollRun["status"]) => t(`payroll.run.${status}`);
export const runName = (run: PayrollRun, group?: PayGroup) => group && group.id === run.pay_group_id && group.legal_entity_id === run.legal_entity_id && run.kind && run.attribution_month
  ? t("payroll.runLabel", { group: group.name, month: run.attribution_month, kind: t(`payroll.create.kind.${run.kind}`) })
  : run.pay_group_id ? t("payroll.runName") : run.source_label;
export function cited(rate: Pick<PayrollRate, "instrument_ko" | "article_ko" | "promulgation_ko" | "enforced_on" | "source_url" | "retrieved_on" | "provenance_ko">) {
  try {
    return [rate.instrument_ko, rate.article_ko, rate.promulgation_ko, rate.enforced_on, rate.retrieved_on, rate.provenance_ko].every(v => !!v.trim()) && new URL(rate.source_url).protocol === "https:";
  } catch { return false; }
}
/** The stored quantity as shown; a contribution ratio reads as its exact percent, and one with no finite decimal stays a ratio. */
export function rateValue(rate: PayrollRate) {
  if (!cited(rate) || rate.status === "HELD" || rate.value === null) return t("payroll.reference.held");
  const percent = rate.rate_num !== null && rate.rate_den !== null && rate.value === `${rate.rate_num}/${rate.rate_den}` ? exactPercent(rate.rate_num, rate.rate_den) : null;
  return percent === null ? rate.value : `${percent}%`;
}
/**
 * The hourly wage the minimum-wage check used, in whole won with the fraction dropped as the server does (the floor is whole
 * won, so the comparison is the same); held while its source is not cited.
 */
export const hourlyWage = (won: number | null, cited: boolean) =>
  won === null ? t("payroll.employee.unavailable") : cited && Number.isSafeInteger(won) ? fmtWon(won) : t("payroll.reference.held");
export const referenceStatus = (rates: PayrollRates) => !rates.adopted ? t("payroll.reference.noPack") : rates.items.length ? null : t("payroll.reference.empty");

const stages = ["attendance", "calculate", "exceptions", "approval", "payment", "delivery"] as const;
const currentStage = {
  STAGED: "attendance", BLOCKED_LEGAL_GATE: "attendance", READY_FOR_REVIEW: "attendance",
  ATTENDANCE_CLOSED: "calculate", CALCULATING: "calculate", CALCULATED: "exceptions", REJECTED: "exceptions",
  SUBMITTED: "approval", APPROVED: "payment", DISBURSEMENT_SCHEDULED: "payment", PAID: "delivery", ISSUED: "complete", VOID: "void",
} as const satisfies Record<PayrollRun["status"], typeof stages[number] | "complete" | "void">;
export function runStages(status: PayrollRun["status"]) {
  const stage = currentStage[status];
  const current = stage === "complete" ? stages.length : stage === "void" ? -1 : stages.indexOf(stage);
  return stages.map((key, index) => ({ key, state: index === current ? "current" as const : index < current ? "done" as const : "waiting" as const }));
}

import type { components } from "@console/api/schema";
export type PayslipDraft = components["schemas"]["PayrollPayslipDraft"];
export type Instrument = components["schemas"]["PayrollStatutoryInstrument"];
export const instrumentCited = (instrument: Instrument, provenance: string = instrument.name_ko) => cited({ instrument_ko: instrument.name_ko, article_ko: instrument.article_ko, promulgation_ko: instrument.promulgation_ko, enforced_on: instrument.enforced_on, source_url: instrument.url, retrieved_on: instrument.retrieved_on, provenance_ko: provenance });
export const contractCited = (contract: PayslipDraft["contract"]) => !!contract?.source_note.trim() && Number.isSafeInteger(contract.amount_won);
type MinimumCheck = NonNullable<PayslipDraft["minimum_wage_check"]>;
/**
 * The monthly standard hours the minimum-wage check used, by source, and a line when the contract's working day and the
 * contract wage's stored hours differ by more than an hour (more than the rounding of one week).
 */
export function standardHoursText(check: Pick<MinimumCheck, "monthly_standard_hours" | "monthly_standard_hours_source">, stored: number | undefined) {
  const hours = check.monthly_standard_hours;
  if (hours == null) return null;
  const working = check.monthly_standard_hours_source === "CONTRACT_WORKING_DAY";
  return {
    hours: t(working ? "payroll.employee.standardHours.workingDay" : "payroll.employee.standardHours.contractWage", { hours }),
    differ: working && stored != null && Math.abs(stored - hours) > 1 ? t("payroll.employee.standardHours.differ", { stored, hours }) : null,
  };
}
type Deduction = NonNullable<PayslipDraft["deductions"]>[number];
export const deductionSourcesCited = (row: Deduction) => instrumentCited(row.instrument, row.provenance_ko) && (!row.share_instrument || instrumentCited(row.share_instrument, row.provenance_ko));
export const deductionCited = (row: Deduction) => !row.blocked_by && Number.isSafeInteger(row.employee_won) && deductionSourcesCited(row);
export function insuranceCited(data: PayslipDraft) {
  const rows = data.deductions?.filter(row => !row.employer_only) ?? [];
  return rows.length > 0 && rows.every(deductionCited) && Number.isSafeInteger(data.total_employee_insurance_won)
    && rows.reduce((sum, row) => sum + row.employee_won!, 0) === data.total_employee_insurance_won;
}
type MinimumWageBlocker = "MINIMUM_WAGE_BELOW_FLOOR" | "MINIMUM_WAGE_NOT_COMPARABLE";
export function draftBlockers(data: PayslipDraft): string[] {
  // Preserve minimum-wage findings from older servers that still send prose.
  // A blocker is its code: the server's diagnostics after the colon are for logs, not for the reader.
  const codes = data.blockers.map(code => { const key = code.split(":")[0]!.trim(); return Object.hasOwn(legacyPayrollBlockers, key) ? legacyPayrollBlockers[key as keyof typeof legacyPayrollBlockers] : key; });
  const check = data.minimum_wage_check;
  const minimum: MinimumWageBlocker | null = check?.passes === false ? "MINIMUM_WAGE_BELOW_FLOOR" : check?.passes === null ? "MINIMUM_WAGE_NOT_COMPARABLE" : null;
  return [...new Set([...codes, ...(minimum ? [minimum] : [])])];
}

const blockerLabels = { MINIMUM_WAGE_BELOW_FLOOR: "payroll.employee.minimumBelow", MINIMUM_WAGE_NOT_COMPARABLE: "payroll.employee.minimumIncomparable", ATTENDANCE_INCOMPLETE: "payroll.employee.attendanceIncomplete", ATTENDANCE_NOT_CLOSED: "payroll.employee.attendanceNotClosed", WITHHOLDING_NOT_COMPUTED: "payroll.employee.withholdingMissing", CONTRACT_WAGE_NOT_IN_FORCE: "payroll.employee.noContract", HOURLY_WAGE_NOT_SUPPORTED_IN_THIS_SLICE: "payroll.employee.hourlyUnsupported", PROVISIONAL_SETTLEMENT_EXCEEDS_DEDUCTIONS: "payroll.employee.settlementExceedsDeductions", SOURCE_TIME_UNREADABLE: "payroll.employee.sourceTimeUnreadable", NTS_WITHHOLDING_RETRO_SPANS_MONTHS: "payroll.employee.retroSpansMonths", CONTRACT_TERMS_REQUIRES_PRORATION: "payroll.employee.contractProration", REGISTER_MISMATCH: "payroll.employee.registerMismatch", REGISTER_DEDUCTIONS_MISMATCH: "payroll.employee.registerDeductionsMismatch", EARNING_ITEMS_INVALID: "payroll.employee.earningItemsInvalid" } as const;
/** Blockers the person's verified pay, recorded in the run's calculation, fixes. */
export const RECORD_PAY_FIXES: ReadonlySet<string> = new Set(["NTS_WITHHOLDING_RETRO_SPANS_MONTHS", "CONTRACT_TERMS_REQUIRES_PRORATION", "REGISTER_MISMATCH", "REGISTER_DEDUCTIONS_MISMATCH", "EARNING_ITEMS_INVALID"]);
export function blockerText(code: string) {
  const key = code.split(":")[0]!;
  return Object.hasOwn(blockerLabels, key) ? t(blockerLabels[key as keyof typeof blockerLabels]) : t("payroll.employee.blocker", { code: key.trim() });
}

const RUN_CSV_HEADERS = [
  "payroll.run.col.name",
  "payroll.run.col.unit",
  "payroll.run.col.basePay",
  "payroll.run.col.overtimePay",
  "payroll.run.col.mealAllowance",
  "payroll.run.retroAdjustment",
  "payslip.item.otherAllowance",
  "payroll.run.col.grossTotal",
  "enum.insurer.NPS",
  "enum.insurer.NHIS",
  "payroll.run.col.longTermCare",
  "enum.insurer.EI",
  "payroll.run.col.incomeTax",
  "payroll.run.col.localIncomeTax",
  "payslip.deduction.PROVISIONAL_SETTLEMENT",
  "payroll.run.col.deductionsTotal",
  "payroll.run.col.netPay",
  "payroll.run.col.workDays",
  "payroll.run.col.leaveUsed",
] as const satisfies readonly Parameters<typeof t>[0][];

export function buildRunCsvHeader(): string[] {
  return RUN_CSV_HEADERS.map(key => t(key));
}

export function buildRunStageSteps(run: PayrollRunDetail["run"]) {
  return runStages(run.status).map(step => ({
    ...step,
    label: t(`payroll.stage.${step.key}`),
  }));
}

export function buildRunStatusSegments({
  runHeadcount,
  rangeFrom,
  rangeTo,
  checkedLines,
  selectedStatusLine,
  selectedStatusCount,
  selectedStatusName,
  attentionCount,
  hasBankIssues,
  wholeRun = false,
}: {
  runHeadcount: number;
  rangeFrom: number;
  rangeTo: number;
  checkedLines: readonly PayrollLineSummary[];
  selectedStatusLine?: PayrollLineSummary;
  selectedStatusCount: number;
  selectedStatusName: string;
  attentionCount: number;
  hasBankIssues: boolean;
  /** The register is narrowed while the headcount is the whole run's. */
  wholeRun?: boolean;
}) {
  const selectedNetWon =
    checkedLines.length > 1
      ? checkedLines.every(line => typeof line.net_won === "number" && Number.isFinite(line.net_won))
        ? checkedLines.reduce((sum, line) => sum + line.net_won!, 0)
        : null
      : (selectedStatusLine?.net_won ?? null);

  return [
    { id: "target", tone: "strong" as const, content: t(wholeRun ? "payroll.run.statusTargetWholeRun" : "payroll.run.statusTarget", { count: runHeadcount }) },
    ...(rangeTo > 0 ? [{ id: "shown", content: t("payroll.run.statusShown", { from: rangeFrom, to: rangeTo }) }] : []),
    ...(selectedStatusLine && selectedStatusCount > 0
      ? [
          {
            id: "selected",
            content: t("payroll.run.statusSelected", { count: selectedStatusCount, name: selectedStatusName }),
          },
          ...(selectedNetWon != null
            ? [{ id: "selected-net", content: t("payroll.run.statusSelectedNet", { amount: fmtNumber(selectedNetWon) }) }]
            : []),
        ]
      : []),
    ...(attentionCount > 0
      ? [
          {
            id: "attention",
            tone: "attention" as const,
            content: hasBankIssues
              ? t("payroll.run.statusBankHold", { count: attentionCount })
              : t("payroll.run.statusAttention", { count: attentionCount }),
          },
        ]
      : []),
  ];
}

/** What issuing payslips did: the count issued, and how many still wait for an account to receive theirs. */
export function issuedReceipt(summary: Pick<components["schemas"]["PayrollPayslipDeliverySummary"], "issued" | "unlinked_employees">) {
  const waiting = summary.unlinked_employees?.length ?? 0;
  return waiting ? t("payrollRun.issuePayslips.doneWaiting", { issued: summary.issued, waiting }) : t("payrollRun.issuePayslips.done");
}

type BankTransferSummary = NonNullable<PayrollRunDetail["bank_transfer"]>;
/** The bank file's title and one row per person it leaves unpaid, with their net and why; empty when it pays all. */
export function unpaidByBankFile(summary: BankTransferSummary | null | undefined) {
  if (!summary || summary.outstanding_won <= 0) return null;
  return {
    title: t("payrollRun.unpaid.title", { count: summary.unpaid.length, amount: fmtWon(summary.outstanding_won) }),
    rows: summary.unpaid.map((row) => ({
      key: row.line_id,
      name: row.employee_name,
      reason: codeText(`payroll.exports.bank.reason.${row.reason}`, row.reason),
      net: row.net_pay_won != null ? fmtWon(row.net_pay_won) : "—",
    })),
  };
}

/** What a close check looks at. */
export const preflightLabel = ({ key, label_ko }: { key: string; label_ko?: string | null }) =>
  key === "workplace_attendance_close" ? t("payroll.preflight.workplaceClose")
    : key === "unrecorded_days" ? t("payrollRun.preflight.unrecordedDays")
      : key === "period_lock" ? t("attendance.close.periodLock") : (label_ko ?? key);

/** A close check's coded note in words; a note with no code of its own stays unshown. */
export function preflightNote(note: string | null | undefined) {
  const [code, first = "", second = "", from = "", to = ""] = (note ?? "").split(":");
  const months = (list: string) => list.split(",").join(", ");
  if (code === "snapshot_pending") return t("payrollRun.preflight.snapshotPending", { months: months(first) });
  if (code === "pay_group_lock_at_close") return t("payrollRun.preflight.payGroupLock");
  if (code === "unclosed_workplaces") return t("payrollRun.preflight.unclosedWorkplaces", { count: Number(first), months: months(second) });
  if (code === "period_uncovered") return t("payrollRun.preflight.periodUncovered", { ranges: dayRanges(note ?? "") });
  if (code === "attendance_missing") return t("payrollRun.preflight.attendanceMissing", { count: Number(first) });
  if (code === "leave_pending") return t("payrollRun.preflight.leavePending", { count: Number(first) });
  const planned = PLANNED_DAYS[code ?? ""];
  if (planned) return t(planned, { count: Number(first), days: Number(second), span: daySpan({ from, to }) });
  if (code === "roster_empty") return t("payrollRun.preflight.rosterEmpty");
  if (code === "pay_group_roster_ambiguous") return t("common.failed.code.pay_group_roster_ambiguous");
  return undefined;
}

/** `{code}:{people}:{days}:{first day}:{last day}`: planned days without a record, by what the run does about them. */
const PLANNED_DAYS: Record<string, MessageId> = {
  days_asked: "payrollRun.preflight.daysAsked",
  days_to_come: "payrollRun.preflight.daysToCome",
  days_in_monthly_pay: "payrollRun.preflight.daysInMonthlyPay",
  wage_unit_missing: "payrollRun.preflight.wageUnitMissing",
};

/** A run of days, a single day by itself. */
export const daySpan = ({ from, to }: { from: string; to: string }) =>
  from === to ? fmtDate(from) : t("payrollRun.preflight.periodRange", { from: fmtDate(from), to: fmtDate(to) });

/** `period_uncovered:{start}:{end}[:{start}:{end}…]`'s runs of days, in words. */
function dayRanges(note: string) {
  const days = note.split(":").slice(1);
  const ranges = [];
  for (let i = 0; i + 1 < days.length; i += 2) ranges.push(daySpan({ from: days[i]!, to: days[i + 1]! }));
  return ranges.join(", ");
}

/** The first run of days a lock check found no payroll lock over (`period_uncovered:{start}:{end}…`), for the one-press
 *  lock; the check then names the next. */
export function uncoveredSpan(note: string | null | undefined) {
  const [code, start, end] = (note ?? "").split(":");
  return code === "period_uncovered" && start && end ? { start, end } : undefined;
}

export function payrollLifecycleError(code: string) {
  const key = payrollErrorMessageKey(code);
  return key && isMessageId(key) ? t(key) : undefined;
}

/** The run changed since the version a decision named. */
export const isStaleVersion = (error: unknown) => error instanceof ApiError && error.code === "stale_version";

/** Whose pay source an upload refused, and which earning item in it. */
export function refusedSource(error: unknown) {
  const { employee_display_name: name, earning_code: code } = error instanceof ApiError ? error.details : {};
  return [name, code].filter(part => typeof part === "string").join(" · ");
}

type EarningItem = NonNullable<PayrollLineSummary["earning_items"]>[number];
const EARNING_LABELS = {
  BASE: "payslip.item.basePay", PREMIUM: "payslip.item.premium", MEAL: "payslip.item.mealAllowance", ALLOWANCE: "payslip.item.allowance",
} as const;

/** The exact arithmetic behind an item, its hourly rate never rounded; empty for a fixed amount, which needs none. */
function earningTerms(item: EarningItem["items"][number]) {
  const supplement = fmtNumber(item.supplement_won) + (item.divisor === 1 ? "" : ` ÷ ${fmtNumber(item.divisor)}`);
  const rate = !item.supplement_won ? fmtNumber(item.rate_won) : item.rate_won ? `(${fmtNumber(item.rate_won)} + ${supplement})` : supplement;
  const over = item.units_divisor ?? 1;
  const units = exactPercent(item.units_micros, 100_000_000) ?? "";
  // Minutes on an hourly rate are divided by 60.
  const time = over === 1 ? units : over === 60 && /^\d+$/.test(units) ? fmtMinutes(Number(units)) : `${units} ÷ ${fmtNumber(over)}`;
  const factor = exactPercent(item.factor_bps, 1_000_000) ?? "";
  const terms = [rate, ...(time === "1" ? [] : [time]), ...(factor === "1" ? [] : [factor])];
  return terms.length > 1 || item.supplement_won ? terms.join(" × ") : "";
}

/** The calculated earning items as ledger rows; the overtime attendance approved sits on the first premium it pays. */
export function earningItemRows(items: readonly EarningItem[] | undefined, overtime?: string) {
  const premium = items?.findIndex(item => item.bucket === "PREMIUM");
  return (items ?? []).map((item, index) => ({
    key: `item-${index}`,
    label: item.time_offset_for ? t("payslip.item.timeOffset")
      : Object.hasOwn(EARNING_LABELS, item.bucket) ? t(EARNING_LABELS[item.bucket as keyof typeof EARNING_LABELS]) : item.bucket,
    detail: [
      ...item.codes.map(code => {
        const priced = item.items.find(entry => entry.code === code);
        return [code, item.time_offset_for && `→ ${item.time_offset_for}`, priced && earningTerms(priced)].filter(Boolean).join(" ");
      }),
      ...(index === premium && overtime ? [overtime] : []),
    ].join(" · "),
    amount: fmtNumber(item.amount_won),
    numericValue: item.amount_won,
  }));
}

type EmployerReceipt = NonNullable<PayrollLineSummary["employer_contributions"]>;
type EmployerPremium = NonNullable<EmployerReceipt["workers_compensation"]>;
function premiumLabel(p: EmployerPremium | null) {
  if (!p) return t("payrollRun.employer.missing");
  if (p.method === "EXEMPT") return t("payrollRun.employer.exempt");
  if (p.amount_won === null) return t("payrollRun.employer.awaitAgency", { ppm: fmtNumber(p.rate_ppm ?? 0) });
  const amount = fmtWon(p.amount_won);
  if (p.method === "AGENCY_AMOUNT") return t("payrollRun.employer.assessed", { amount });
  const result = t("payrollRun.employer.computed", { amount, ppm: fmtNumber(p.rate_ppm!), base: fmtNumber(p.assessment_base_won!) });
  if (p.industry_code) return t("payrollRun.employer.industry", { result, code: p.industry_code, commute: fmtNumber(p.commuting_rate_ppm ?? 0) });
  return result;
}

export function employerPremiumRows(receipt?: EmployerReceipt | null) {
  if (!receipt) return [{ key: "insurance-status", label: t("payrollRun.employer.evidence"), value: t("payrollRun.employer.missing") }];
  if (receipt.requires_placement_review) return [{ key: "insurance-status", label: t("payrollRun.employer.evidence"),
    value: t("payrollRun.employer.placementReview", { reference: receipt.evidence_ref }) }];
  return [
    { key: "stabilization", label: t("payrollRun.employer.stabilization"), value: premiumLabel(receipt.employment_stabilization) },
    { key: "workers-compensation", label: t("payrollRun.employer.accident"), value: premiumLabel(receipt.workers_compensation) },
    { key: "insurance-source", label: t("payrollRun.employer.evidence"), value: t("payrollRun.employer.reference",
      { month: receipt.assessment_month, reference: receipt.evidence_ref }) },
  ];
}

/** What an exception of a run asks, in one line. */
export function exceptionSummary(exc: PayrollException): string {
  const base = t(`payrollRun.exceptions.kind.${exc.kind}`);
  const { unlisted_days = [], awaited_days = [], uncounted_days = [] } = exc.detail;
  if (unlisted_days.length || awaited_days.length || uncounted_days.length) {
    return [
      ...unlisted_days.map((days) => t("payrollRun.exceptions.unlistedDays", { span: daySpan(days) })),
      ...awaited_days.map((days) =>
        t("payrollRun.exceptions.awaitedDays", { span: daySpan(days), group: days.pay_group ?? t("payrollRun.exceptions.anotherGroup") })),
      ...uncounted_days.map((days) =>
        t(days.counted_in ? "payrollRun.exceptions.uncountedEarlier" : "payrollRun.exceptions.uncountedDays",
          { span: daySpan(days), hours: fmtMinutes(days.scheduled_minutes), month: fmtMonth(days.counted_in) })),
    ].join(" · ");
  }
  const hours = typeof exc.detail.overtime_hours === "number" ? exc.detail.overtime_hours : null;
  if (exc.kind === "OVERTIME_ALLOWANCE" && hours !== null && hours > 0) {
    return t("payrollRun.exceptions.overtimeSummary", { summary: base, hours: fmtNumber(hours) });
  }
  return base || exc.summary_ko;
}

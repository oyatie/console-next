// SPDX-License-Identifier: LicenseRef-Proprietary
import { t, type MessageId } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { unpaidTimeRows, workedTime } from "../../lib/worked-time";
import {
  buildEarningLines,
  buildWorkSummary,
  isKnownDeductionCode,
  type KnownDeductionCode,
  type PayslipPayload,
} from "./domain/payslip";
import type { ShowPay } from "./ui/hidden-pay";

const DEDUCTION_KEY_MAP: Record<KnownDeductionCode, MessageId> = {
  NATIONAL_PENSION: "payslip.deduction.NATIONAL_PENSION",
  HEALTH_INSURANCE: "payslip.deduction.HEALTH_INSURANCE",
  LONG_TERM_CARE: "payslip.deduction.LONG_TERM_CARE",
  EMPLOYMENT_INSURANCE: "payslip.deduction.EMPLOYMENT_INSURANCE",
  INCOME_TAX: "payslip.deduction.INCOME_TAX",
  LOCAL_INCOME_TAX: "payslip.deduction.LOCAL_INCOME_TAX",
  PROVISIONAL_SETTLEMENT: "payslip.deduction.PROVISIONAL_SETTLEMENT",
};

type PresentedLedgerRow = {
  key: string;
  label: string;
  detail?: string;
  amount: string;
  numericValue?: number;
};

type PresentedStatItem = {
  key: string;
  label: string;
  value: string;
  meta?: string;
};

/** What was paid, with the hours of overtime, night and holiday work beside their pay or on lines of their own: a payslip has to state them. */
export function presentEarningRows(payload: PayslipPayload): PresentedLedgerRow[] {
  const labels = {
    BASE: "payslip.item.basePay", PREMIUM: "payslip.item.premium",
    MEAL: "payslip.item.mealAllowance", ALLOWANCE: "payslip.item.allowance",
  } as const;
  const lines = buildEarningLines(payload);
  const premium = lines.findIndex(line => line.kind === "overtime" || (line.kind === "issued" && line.bucket === "PREMIUM" && line.amountWon > 0));
  const time = workedTime(payload.workedTime);
  return [...lines.map((line, index) => {
    if (line.kind === "issued") {
      return {
        key: "issued-" + index,
        label: line.timeOffsetFor ? t("payslip.item.timeOffset") : t(labels[line.bucket]),
        detail: line.timeOffsetFor ? [line.codes[0], line.timeOffsetFor].join(" → ") : [...line.codes, ...(index === premium ? time : [])].join(" · "),
        amount: fmtNumber(line.amountWon),
        numericValue: line.amountWon,
      };
    }
    if (line.kind === "base") {
      return {
        key: "base",
        label: t("payslip.item.basePay"),
        amount: fmtNumber(line.amountWon),
        numericValue: line.amountWon,
      };
    }
    if (line.kind === "overtime") {
      return {
        key: "overtime",
        label: t("payslip.item.overtimePay"),
        detail: time.join(" · ") || undefined,
        amount: fmtNumber(line.amountWon),
        numericValue: line.amountWon,
      };
    }
    if (line.kind === "retro") {
      return {
        key: "retro",
        label: t("payslip.item.retroAdjustment"),
        amount: fmtNumber(line.amountWon),
        numericValue: line.amountWon,
      };
    }
    if (line.kind === "other") {
      return {
        key: "other",
        label: t("payslip.item.otherAllowance"),
        amount: fmtNumber(line.amountWon),
        numericValue: line.amountWon,
      };
    }
    if (line.kind === "meal") {
      return {
        key: "meal",
        label: t("payslip.item.mealAllowance"),
        detail: t("payslip.item.taxExempt"),
        amount: fmtNumber(line.amountWon),
        numericValue: line.amountWon,
      };
    }
    return {
      key: "gross",
      label: t("payslip.item.grossFallback"),
      detail: payload.earningItems === null ? t("payslip.item.unreconciled") : undefined,
      amount: fmtNumber(line.amountWon),
      numericValue: line.amountWon,
    };
  }), ...(premium < 0 ? unpaidTimeRows(payload.workedTime) : [])];
}

export function presentDeductionRows(payload: PayslipPayload): PresentedLedgerRow[] {
  return payload.deductions.map((item, idx) => ({
    key: `${item.code}-${idx}`,
    label: isKnownDeductionCode(item.code)
      ? t(DEDUCTION_KEY_MAP[item.code])
      : item.labelKo ?? item.code,
    detail: item.provisional ? t("payslip.item.provisional") : item.amountWon < 0 ? t("payslip.item.refund") : undefined,
    amount: fmtNumber(item.amountWon),
    numericValue: item.amountWon,
  }));
}

export function presentSummaryStats(payload: PayslipPayload, pay: ShowPay) {
  return [
    { key: "gross", label: t("payslip.grossTotal"), value: pay(payload.grossWon) },
    { key: "deductions", label: t("payslip.deductionsMinus"), value: pay(payload.totalDeductionsWon) },
  ];
}

export function presentContextStats(payload: PayslipPayload): PresentedStatItem[] {
  const work = buildWorkSummary(payload.workDays, payload.paidHolidayDays);
  if (work === null && payload.leaveUsed === null) return [];
  return [
    {
      key: "work",
      label: t("payslip.context.work"),
      value: work !== null ? t("payslip.context.days", { days: fmtNumber(work.totalDays) }) : t("payslip.context.unset"),
      meta:
        work !== null && work.paidHolidayDays !== null
          ? t("payslip.context.workBreakdown", {
              worked: fmtNumber(work.workedDays),
              holiday: fmtNumber(work.paidHolidayDays),
            })
          : undefined,
    },
    {
      key: "leave",
      label: t("payslip.context.leave"),
      value:
        payload.leaveUsed !== null
          ? t("payslip.context.days", { days: fmtNumber(payload.leaveUsed) })
          : t("payslip.context.unset"),
    },
  ];
}

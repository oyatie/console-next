// SPDX-License-Identifier: LicenseRef-Proprietary
import { lazy, Suspense } from "react";
import { chunk } from "../../../lib/chunk-guard";
import { RECORD_PAY_FIXES, blockerText, earningItemRows, employerPremiumRows, pensionReason } from "../present";
import { OvertimeReceiptDownload } from "./run-overtime-receipts";
import { Link } from "@tanstack/react-router";
import { isMessageId, t } from "@console/i18n";
import { fmtDate, fmtMinutes, fmtNumber } from "@console/i18n/format";
import { ExternalLink } from "lucide-react";
import { Button } from "../../../ui/button/button";
import { buttonClass } from "../../../ui/button/button-class";
import { Chip } from "../../../ui/chip";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Ledger, type LedgerRow, type LedgerTotalRow } from "../../../ui/ledger/ledger";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { RegisterNetBox, RegisterNowrap, RegisterPreviewCols } from "../../../ui/patterns/register-totals-parts";
import {
  DEDUCTION_CODES, blockerCode, deductionAmount, deductionRateBasis, hasBankBlocker, otherPayWon,
  type PayrollLineSummary, type PayrollRates, type PayrollRunDetail,
} from "../domain/run-register";

// Only for whoever starts in the run's month or is over 60.
const PensionWish = lazy(() => chunk(import("./pension-wish")).then(m => ({ default: m.PensionWish })));

const DEDUCTION_LABEL_KEY = {
  NATIONAL_PENSION: "enum.insurer.NPS",
  HEALTH_INSURANCE: "enum.insurer.NHIS",
  LONG_TERM_CARE: "payroll.run.col.longTermCare",
  EMPLOYMENT_INSURANCE: "enum.insurer.EI",
  INCOME_TAX: "payroll.run.col.incomeTax",
  LOCAL_INCOME_TAX: "payroll.run.col.localIncomeTax",
  PROVISIONAL_SETTLEMENT: "payslip.deduction.PROVISIONAL_SETTLEMENT",
} as const satisfies Record<(typeof DEDUCTION_CODES)[number], Parameters<typeof t>[0]>;

export function RunPayslipPreview({
  detail,
  line,
  rates,
  onRecordPay,
}: {
  detail: PayrollRunDetail;
  line: PayrollLineSummary;
  rates?: PayrollRates;
  /** Opens the run's calculation, where the person's verified pay is recorded; absent when the reader cannot calculate. */
  onRecordPay?: () => void;
}) {
  // The month the attendance is of, whichever month the run is named after.
  const monthText = t("attendanceHolidays.monthN", { n: Number((detail.run.variable_period_end ?? detail.run.period_end).slice(5, 7)) });
  // Premiums are those of the month worked; only the tax table follows the pay date.
  const rateDate = (code: (typeof DEDUCTION_CODES)[number]) => (code === "INCOME_TAX" && detail.run.pay_date) || detail.run.period_end;
  const extraLine = line as PayrollLineSummary & { retro_adjustment_won?: number | null; wage_source_kind?: string | null; provisional?: boolean };
  const retroWon = extraLine.retro_adjustment_won;
  const isProvisional = Boolean(extraLine.provisional);
  // Why the line has no amounts, when the calculation stored a reason: a code, never the sentences of a line not yet calculated.
  const lineBlockers = line.blockers.map(blockerCode).filter(code => /^[A-Z][A-Z0-9_]*(:|$)/.test(code));
  const notComputed = lineBlockers.length ? lineBlockers.map(blockerText).join(" · ") : t("payroll.employee.notComputed");
  // Source cells the roster could not read: noted on the line, never holding it.
  const notices = [...new Set((line.notices ?? []).map(blockerText))];
  // Overtime as stated in minutes; a line written by an older release keeps its hours.
  const overtimeDetail =
    line.overtime_minutes != null && line.overtime_minutes > 0
      ? t("payroll.run.overtimeTimeDetail", { time: fmtMinutes(line.overtime_minutes), month: monthText })
      : line.overtime_hours != null && line.overtime_hours > 0
        ? t("payroll.run.overtimeDetail", { hours: line.overtime_hours, month: monthText })
        : undefined;
  const wageSourceKey = extraLine.wage_source_kind ? `payroll.run.wageSource.${extraLine.wage_source_kind}` : "";
  const wageSourceDetail = wageSourceKey && isMessageId(wageSourceKey) ? t(wageSourceKey) : undefined;
  const otherWon = otherPayWon(line);
  const itemRows = earningItemRows(line.earning_items, overtimeDetail);
  // Approved overtime that no item pays keeps its own row.
  const overtimeUnpaid = overtimeDetail && !line.earning_items?.some(item => item.bucket === "PREMIUM");
  // Beside pay of no stated purpose, no overtime pay may as well mean that it is in there.
  const overtimeWon = overtimeDetail && otherWon ? line.overtime_pay_won || null : line.overtime_pay_won;
  const hasBreakdown = line.base_pay_won != null || line.overtime_pay_won != null || line.meal_allowance_won != null || (retroWon != null && retroWon !== 0);
  const earningsRows: LedgerRow[] = hasBreakdown
    ? [
        ...itemRows,
        ...(line.base_pay_won != null && !itemRows.length
          ? [
              {
                key: "base-pay",
                label: t("payroll.run.col.basePay"),
                detail: wageSourceDetail,
                amount: fmtNumber(line.base_pay_won),
                numericValue: line.base_pay_won,
              },
            ]
          : []),
        ...((line.overtime_pay_won != null || overtimeDetail) && (!itemRows.length || overtimeUnpaid)
          ? [
              {
                key: "overtime-pay",
                label: t("payroll.run.col.overtimePay"),
                detail: overtimeDetail,
                amount: overtimeWon == null ? "—" : fmtNumber(overtimeWon),
                numericValue: overtimeWon ?? undefined,
              },
            ]
          : []),
        ...(line.meal_allowance_won != null && !itemRows.length
          ? [
              {
                key: "meal-allowance",
                label: t("payroll.run.col.mealAllowance"),
                detail: t("payroll.run.taxExempt"),
                amount: fmtNumber(line.meal_allowance_won),
                numericValue: line.meal_allowance_won,
              },
            ]
          : []),
        ...(retroWon != null && retroWon !== 0
          ? [
              {
                key: "retro-adjustment",
                label: t("payroll.run.retroAdjustment"),
                amount: fmtNumber(retroWon),
                numericValue: retroWon,
              },
            ]
          : []),
        ...(otherWon && !itemRows.length
          ? [{ key: "other-pay", label: t("payslip.item.otherAllowance"), amount: fmtNumber(otherWon), numericValue: otherWon }]
          : []),
      ]
    : line.gross_won != null
      ? [
          {
            key: "gross-line",
            label: t("payroll.employee.gross"),
            detail: overtimeDetail,
            amount: fmtNumber(line.gross_won),
            numericValue: line.gross_won,
          },
        ]
      : [];
  const earningsTotalsList: LedgerTotalRow[] = [];
  if (line.gross_won != null) {
    earningsTotalsList.push({
      key: "gross-total",
      label: t("payroll.run.col.grossTotal"),
      amount: fmtNumber(line.gross_won),
      numericValue: line.gross_won,
      kind: "total",
    });
  }
  if (hasBreakdown && line.taxable_won != null) {
    earningsTotalsList.push({
      key: "taxable-total",
      label: t("payroll.run.taxablePay"),
      detail: t("payroll.run.taxableDetail"),
      amount: fmtNumber(line.taxable_won),
      numericValue: line.taxable_won,
      kind: "note",
      tone: "muted",
    });
  }
  const earningsTotals: LedgerTotalRow[] | undefined = earningsTotalsList.length > 0 ? earningsTotalsList : undefined;

  const deductionRows: LedgerRow[] = DEDUCTION_CODES.flatMap(code => {
    const amt = deductionAmount(line, code);
    if (amt == null) return [];
    const basis = deductionRateBasis(code, line, rates, rateDate(code));
    // A premium that is not taken has a reason, not a rate.
    const row = line.deductions?.find(deduction => deduction.code === code);
    const none = amt === 0 ? row?.none_because : undefined;
    const after60 = none === "OVER_60" || row?.by_wish === "AFTER_60";
    const maySay = code === "NATIONAL_PENSION" && onRecordPay && line.employee_id && (after60 || row?.by_wish || none === "NEXT_MONTH" || none === "UNDER_A_MONTH");
    const detailText = pensionReason(none)
      ?? (row?.by_wish === "AFTER_60" ? (maySay ? undefined : t("payrollRun.pension.after60"))
        : basis && (amt !== 0 || code !== "NATIONAL_PENSION") ? t(`payroll.run.rateNote.${basis.kind}`, { rate: "rate" in basis ? basis.rate : "" }) : undefined);
    return [
      {
        key: code,
        label: t(DEDUCTION_LABEL_KEY[code]),
        detail: maySay ? <>{detailText}<Suspense fallback={null}><PensionWish key={line.id} run={detail.run.id} employee={line.employee_id!} after60={after60} wished={Boolean(row?.by_wish)} /></Suspense></> : detailText,
        amount: fmtNumber(amt),
        numericValue: amt,
      },
    ];
  });
  const deductionTotals: LedgerTotalRow[] | undefined =
    line.total_deductions_won != null
      ? [
          {
            key: "ded-total",
            label: t("payroll.run.col.deductionsTotal"),
            amount: fmtNumber(line.total_deductions_won),
            numericValue: line.total_deductions_won,
            kind: "total",
          },
        ]
      : undefined;

  const bankMissing = !line.bank_account_registered || hasBankBlocker(line);
  const netFormula =
    line.gross_won != null && line.total_deductions_won != null
      ? `${fmtNumber(line.gross_won)} − ${fmtNumber(line.total_deductions_won)}`
      : undefined;
  const headerMeta = [
    [line.employee_display_name, line.employee_number].filter(Boolean).join(" "),
    line.org_unit || line.employee_company || "—",
    line.position || null,
  ]
    .filter(Boolean)
    .join(" · ");

  return (
    <>
      <PaneHead
        title={t("payroll.run.previewTitle")}
        meta={headerMeta}
        actions={
          <>
            {onRecordPay && lineBlockers.some(code => RECORD_PAY_FIXES.has(code)) && (
              <Button variant="primary" size="sm" onClick={onRecordPay}>
                <RegisterNowrap>{t("payroll.run.recordVerifiedPay")}</RegisterNowrap>
              </Button>
            )}
            {line.employee_id ? (
              <Link to="/people/$id" params={{ id: line.employee_id }} className={buttonClass("secondary", { size: "sm" })}>
                <ExternalLink size={12} aria-hidden="true" />
                <RegisterNowrap>{t("payroll.run.openCard")}</RegisterNowrap>
              </Link>
            ) : null}
          </>
        }
      />
      <RegisterPreviewCols
        left={
          <Ledger
            title={t("payroll.run.colGroup.earnings")}
            detailLayout="column"
            rows={earningsRows}
            totals={earningsTotals}
            empty={t("payroll.employee.notComputed")}
          />
        }
        middle={
          <Ledger
            title={t("payroll.run.colGroup.deductions")}
            headerTag={isProvisional ? <Chip tone="warn">{t("payroll.run.provisionalBadge")}</Chip> : undefined}
            detailLayout="column"
            rows={deductionRows}
            totals={deductionTotals}
            empty={notComputed}
          />
        }
        right={
          <RegisterNetBox
            label={t("payroll.run.col.netPay")}
            formula={netFormula}
            amount={line.net_won != null ? t("payroll.employee.won", { amount: fmtNumber(line.net_won) }) : "—"}
            details={
              <KeyValue
                readOnly
                density="dense"
                items={[
                  ...(isProvisional
                    ? [{ key: "provisional", label: t("payroll.run.provisionalBadge"), value: t("payroll.run.provisionalNotice") }]
                    : []),
                  ...employerPremiumRows(line.employer_contributions),
                  ...(notices.length ? [{ key: "notices", label: t("payroll.run.sourceNotice"), value: notices.join(" · ") }] : []),
                  {
                    key: "payDate",
                    label: t("payroll.create.payDate"),
                    value: detail.run.pay_date && /^\d{4}-\d{2}-\d{2}$/.test(detail.run.pay_date) ? (
                      <RegisterNowrap>
                        <time dateTime={detail.run.pay_date}>{detail.run.pay_date}</time>
                      </RegisterNowrap>
                    ) : (
                      fmtDate(detail.run.pay_date)
                    ),
                  },
                  ...(line.wage_source_ref ? [{
                    key: "source",
                    label: t("payrollRun.source.reference", { revision: line.wage_source_revision ?? 0 }),
                    value: <>{line.wage_source_ref}{line.overtime_reconciled && line.employee_id &&
                      <OvertimeReceiptDownload run={detail.run.id} employee={line.employee_id} />}</>,
                  }] : []),
                  {
                    key: "bank",
                    label: t("payroll.run.bankField"),
                    value: bankMissing ? t("payroll.run.bankMissingHold") : t("payroll.run.bankRegistered"),
                  },
                  {
                    key: "work",
                    label: t("payroll.run.attendanceLeave"),
                    value:
                      line.work_days != null || line.leave_used != null ? (
                        <>
                          {t("payroll.run.attendanceLeaveVal", { work: line.work_days ?? 0, leave: line.leave_used ?? 0 })}
                          {line.paid_holiday_days != null && line.paid_holiday_days > 0 && (
                            <>
                              {" "}
                              <bdi className="muted">
                                {t("payroll.run.attendanceHolidaySplit", {
                                  worked: Math.max(0, (line.work_days ?? 0) - line.paid_holiday_days),
                                  holiday: line.paid_holiday_days,
                                })}
                              </bdi>
                            </>
                          )}
                        </>
                      ) : (
                        "—"
                      ),
                  },
                ]}
              />
            }
          />
        }
      />
    </>
  );
}

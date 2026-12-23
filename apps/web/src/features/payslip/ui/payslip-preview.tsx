// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { QueryState } from "../../../lib/react/query-state";
import { ReadReference } from "../../../lib/react/read-reference";
import { readFailureText } from "../../../lib/refusal";
import { EmptyState } from "../../../ui/empty-state";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Ledger } from "../../../ui/ledger/ledger";
import { PaneHead } from "../../../ui/pane-grid/pane-grid";
import { RegisterNetBox, RegisterPreviewCols } from "../../../ui/patterns/register-totals-parts";
import { Skeleton } from "../../../ui/skeleton/skeleton";
import { formatShortMonthDay } from "../domain/payslip";
import { presentContextStats, presentDeductionRows, presentEarningRows } from "../present";
import type { ShowPay } from "./payslip-desk";
import type { PayslipState } from "./use-payslip";

const MINUS = " − ";

/** The chosen payslip in three columns: what was paid, what was taken off, and what arrived. */
export function PayslipPreview({ c, pay, days }: { c: PayslipState; pay: ShowPay; days: (value: number | null) => string }) {
  const { payload, detailQuery, month } = c;
  const period = payload && [payload.periodStart, payload.periodEnd].map(formatShortMonthDay);
  const work = payload && presentContextStats(payload).find(item => item.key === "work");
  // Hidden amounts leave the page, not only the eye: no figure stays in a machine-readable value.
  const line = <R extends { numericValue: number }>({ numericValue, ...rest }: R) => ({ ...rest, amount: pay(numericValue) });
  return (
    <>
      <PaneHead
        title={t("payslip.desk.preview", { month: month ? fmtMonth(month) : "" })}
        meta={payload && [
          [payload.employeeDisplayName, payload.employeeNumber].filter(Boolean).join(" "),
          payload.employeeCompany, payload.orgUnit, payload.position,
          period?.every(Boolean) && t("payslip.print.periodRange", { start: period[0]!, end: period[1]! }),
        ].filter(Boolean).join(" · ")}
      />
      <QueryState
        q={detailQuery}
        loading={<Skeleton bones={["short", "title", "row", "row"]} label={t("common.loading")} />}
        denied={
          <EmptyState
            title={t("common.denied.panel")}
            reason={detailQuery.error ? readFailureText(detailQuery.error) : null}
            meta={<ReadReference error={detailQuery.error} />}
          />
        }
      >
        {() => !payload ? <EmptyState title={t("payslip.detail.unavailable")} reason={null} /> : (
          <RegisterPreviewCols
            left={
              <Ledger
                title={t("payslip.earnings")}
                rows={presentEarningRows(payload).map(line)}
                totals={[
                  { key: "gross", label: t("payslip.grossTotal"), amount: pay(payload.grossWon), kind: "total" },
                  ...(payload.taxableWon === null ? [] : [{ key: "taxable", label: t("payslip.desk.taxable"), amount: pay(payload.taxableWon), kind: "note" as const, tone: "muted" as const }]),
                ]}
              />
            }
            middle={
              <Ledger
                title={t("payslip.deductions")}
                rows={presentDeductionRows(payload).map(line)}
                empty={t("payslip.deductionsEmpty")}
                totals={[{ key: "deductions", label: t("payslip.deductionsTotal"), amount: pay(payload.totalDeductionsWon), kind: "total" }]}
              />
            }
            right={
              <RegisterNetBox
                label={t("payslip.netPay")}
                formula={<>{pay(payload.grossWon)}{MINUS}{pay(payload.totalDeductionsWon)}</>}
                amount={pay(payload.netWon, true)}
                details={
                  <KeyValue
                    readOnly
                    density="dense"
                    items={[
                      { key: "payDate", label: t("payslip.payDateLabel"), value: payload.payDate ?? "—" },
                      ...(payload.bankRegistered === null ? [] : [{ key: "bank", label: t("payslip.desk.bank"), value: t(payload.bankRegistered ? "payslip.desk.bankOn" : "payslip.desk.bankOff") }]),
                      { key: "work", label: t("payslip.desk.work"), value: <>{work?.value ?? "—"} · {days(payload.leaveUsed)}{work?.meta && <> <bdi className="muted">{work.meta}</bdi></>}</> },
                    ]}
                  />
                }
              />
            }
          />
        )}
      </QueryState>
    </>
  );
}

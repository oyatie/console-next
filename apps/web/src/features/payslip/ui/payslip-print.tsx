// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { printHtml } from "../../../lib/print-frame";
import { i18n, t } from "@console/i18n";
import { fmtDate, fmtMonth, fmtNumber } from "@console/i18n/format";
import { KeyValue } from "../../../ui/key-value/key-value";
import { Ledger } from "../../../ui/ledger/ledger";
import type { PayslipPayload } from "../domain/payslip";
import { presentContextStats, presentDeductionRows, presentEarningRows } from "../present";

// A paper keeps the locale date form whatever the screen style draws.
const day = (v: unknown) => fmtDate(v, { style: "locale" });

/** Builds a standalone printable payslip document via React static markup (no raw HTML concatenation). */
export function buildPayslipPrintHtml(payload: PayslipPayload, fallbackMonth: string | null): string {
  const month = payload.periodEnd?.slice(0, 7) ?? payload.attributionMonth ?? fallbackMonth;
  const heading = month ? `${fmtMonth(month)} ${t("payslip.title")}` : t("payslip.title");
  const periodRange =
    payload.periodStart && payload.periodEnd
      ? t("payslip.print.periodRange", {
          start: day(payload.periodStart),
          end: day(payload.periodEnd),
        })
      : null;

  const summaryItems = [
    ...(payload.employeeDisplayName
      ? [{ key: "employee", label: t("payslip.print.employee"), value: payload.employeeDisplayName }]
      : []),
    ...(payload.employeeNumber
      ? [{ key: "employeeNumber", label: t("payslip.print.employeeNumber"), value: payload.employeeNumber }]
      : []),
    ...(payload.employeeCompany
      ? [{ key: "company", label: t("payslip.print.company"), value: payload.employeeCompany }]
      : []),
    ...(payload.orgUnit
      ? [{ key: "orgUnit", label: t("payslip.print.orgUnit"), value: payload.orgUnit }]
      : []),
    ...(payload.position
      ? [{ key: "position", label: t("payslip.print.position"), value: payload.position }]
      : []),
    ...(periodRange
      ? [{ key: "period", label: t("payslip.print.period"), value: periodRange }]
      : []),
    ...(payload.payDate
      ? [{ key: "payDate", label: t("payslip.payDateLabel"), value: day(payload.payDate) }]
      : []),
    {
      key: "net",
      label: t("payslip.netPay"),
      value: t("payslip.netAmount", { amount: fmtNumber(payload.netWon) }),
    },
  ];

  const contextItems = presentContextStats(payload).map(item => ({
    key: item.key,
    label: item.label,
    value: item.meta ? `${item.value} (${item.meta})` : item.value,
  }));

  const doc = renderToStaticMarkup(
    <html lang={i18n.locale}>
      <head>
        <meta charSet="utf-8" />
        <title>{heading}</title>
        <link rel="stylesheet" href="/payslip-print.css" />
      </head>
      <body>
        <header>
          <div role="heading" aria-level={1} className="print-title">{heading}</div>
          {payload.employeeCompany ? <div className="meta">{payload.employeeCompany}</div> : null}
        </header>
        <KeyValue readOnly label={heading} items={summaryItems} />
        <Ledger
          level={2}
          title={t("payslip.earnings")}
          unit={t("payslip.unitWon")}
          headerSurface="muted"
          detailLayout="inline"
          rows={presentEarningRows(payload)}
          totals={[
            {
              key: "gross",
              label: t("payslip.grossTotal"),
              amount: fmtNumber(payload.grossWon),
              numericValue: payload.grossWon,
              kind: "total",
            },
          ]}
        />
        <Ledger
          level={2}
          title={t("payslip.deductions")}
          unit={t("payslip.unitWon")}
          headerSurface="muted"
          detailLayout="inline"
          rows={presentDeductionRows(payload)}
          empty={t("payslip.deductionsEmpty")}
          totals={[
            {
              key: "deductions",
              label: t("payslip.deductionsTotal"),
              amount: fmtNumber(payload.totalDeductionsWon),
              numericValue: payload.totalDeductionsWon,
              kind: "total",
            },
          ]}
        />
        {contextItems.length > 0 ? (
          <KeyValue readOnly label={t("payslip.context.label")} items={contextItems} />
        ) : null}
      </body>
    </html>,
  );

  return `<!doctype html>${doc}`;
}

/** Prints the payslip from a hidden frame so mobile and desktop chrome never leak onto the saved PDF. */
export const printPayslip = (payload: PayslipPayload, fallbackMonth: string | null): (() => void) =>
  printHtml(buildPayslipPrintHtml(payload, fallbackMonth));

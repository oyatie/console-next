// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { i18n, t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import { printHtml } from "../../../lib/print-frame";
import type { PayrollWageLedgerReport } from "../api";
import { WageLedgerPreview } from "./run-exports-panels";

/** The wage ledger as a standalone document: every row on paper, nothing of the sheet or the page under it. */
export function wageLedgerPrintHtml(report: PayrollWageLedgerReport): string {
  const title = `${t("payroll.exports.tab.wageLedger")} · ${fmtMonth(report.attribution_month)}`;
  return `<!doctype html>${renderToStaticMarkup(
    <html lang={i18n.locale}>
      <head>
        <meta charSet="utf-8" />
        <title>{title}</title>
        <link rel="stylesheet" href="/statutory-register-print.css" />
      </head>
      <body>
        <div role="heading" aria-level={1} className="print-title">{title}</div>
        <WageLedgerPreview report={report} itemized />
      </body>
    </html>,
  )}`;
}

export const printWageLedger = (report: PayrollWageLedgerReport) => printHtml(wageLedgerPrintHtml(report));

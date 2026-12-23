// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { Check, Download } from "lucide-react";
import { t } from "@console/i18n";
import { fmtMinutes, fmtMonth } from "@console/i18n/format";
import { Button } from "../../../ui/button/button";
import { RegisterBankStatus, RegisterNowrap } from "../../../ui/patterns/register-totals-parts";
import { GroupedTable, type Column } from "../../../ui/table-grouped";
import type { InboxDocSummary } from "../api";
import { formatShortMonthDay } from "../domain/payslip";
import { issuedOn, payslipYearTotals, type PayslipYearRow } from "../domain/payslip-year";
import type { ShowPay } from "./payslip-desk";

const PDF = "PDF";

/** One row per issued payslip of the year, with the year's totals under it. */
export function PayslipYearTable({ year, rows, whole, selectedId, pay, days, onSelect, onSavePdf }: {
  year: string;
  rows: readonly PayslipYearRow[];
  /** False when the list stops inside this year, so a total would leave payslips out. */
  whole: boolean;
  selectedId?: string;
  pay: ShowPay;
  days: (value: number | null) => string;
  onSelect: (id: string) => void;
  onSavePdf: (doc: InboxDocSummary) => void;
}) {
  const totals = payslipYearTotals(whole ? rows : []);
  const time = (minutes: number | null) => (minutes === null ? "—" : fmtMinutes(minutes));
  const columns: Column<PayslipYearRow>[] = [
    { header: t("payslip.period.label"), emphasis: "strong", cell: row => <RegisterNowrap>{fmtMonth(row.month)}</RegisterNowrap> },
    { header: t("payslip.payDateLabel"), type: "date", cell: row => formatShortMonthDay(row.payDate) ?? "—" },
    { header: t("payslip.context.work"), type: "num", cell: row => days(row.workDays) },
    { header: t("payslip.desk.overtime"), type: "duration", cell: row => time(row.overtimeMinutes) },
    { header: t("payslip.context.leave"), type: "num", cell: row => days(row.leaveUsed) },
    { header: t("payslip.grossTotal"), type: "money", cell: row => pay(row.grossWon) },
    { header: t("payslip.deductionsTotal"), type: "money", cell: row => pay(row.deductionsWon) },
    { header: t("payslip.netPay"), type: "money", emphasis: "strong", cell: row => pay(row.netWon) },
    {
      header: t("payslip.desk.state"),
      cell: row => <RegisterBankStatus icon={<Check size={12} aria-hidden="true" />} label={t("payslip.desk.paidIssued", { date: issuedOn(row.doc).slice(5) })} />,
    },
    {
      header: <span className="sr-only">{PDF}</span>,
      type: "action",
      cell: row => (
        <Button size="sm" aria-label={t("payslip.desk.savePdf", { month: fmtMonth(row.month) })} onClick={() => onSavePdf(row.doc)}>
          <Download size={12} aria-hidden="true" />{PDF}
        </Button>
      ),
    },
  ];
  const total = (key: string, content: ReactNode, type: "num" | "duration" | "money" = "money") => ({ key, content, type, emphasis: "strong" as const });
  return (
    <GroupedTable
      label={t("payslip.desk.register", { year })}
      density="compact"
      scrollLayout="auto"
      rows={[...rows]}
      rowId={row => row.doc.id}
      selected={selectedId}
      onSelect={onSelect}
      columnGroups={[
        { key: "month", span: 2 },
        { key: "attendance", label: t("payslip.desk.group.attendance"), span: 3 },
        { key: "amount", label: t("payslip.desk.group.amount"), span: 2 },
        { key: "net", span: 3 },
      ]}
      columns={columns}
      footerRow={{
        key: "year",
        cells: [
          { key: "label", span: 2, emphasis: "strong", content: t("payslip.desk.yearTotal", { year }) },
          total("work", days(totals.workDays), "num"),
          total("overtime", time(totals.overtimeMinutes), "duration"),
          total("leave", days(totals.leaveUsed), "num"),
          total("gross", pay(totals.grossWon)),
          total("deductions", pay(totals.deductionsWon)),
          total("net", pay(totals.netWon)),
          { key: "count", span: 2, content: t("payslip.desk.issuedCount", { count: rows.length }) },
        ],
      }}
    />
  );
}

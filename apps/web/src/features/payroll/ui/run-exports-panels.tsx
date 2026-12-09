// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { Banner } from "../../../ui/banner/banner";
import { Chip } from "../../../ui/chip";
import { StatRow } from "../../../ui/key-value/key-value";
import { Table } from "../../../ui/table";
import type {
  PayrollBankTransferBatch,
  PayrollBankTransferExclusion,
  PayrollBankTransferItem,
  PayrollGlJournalEntry,
  PayrollGlJournalReport,
  PayrollWageLedgerReport,
  PayrollWageLedgerRow,
} from "../api";

function fmtWon(won: number): string {
  return t("payroll.employee.won", { amount: fmtNumber(won) });
}

function fmtMinutes(min: number | null | undefined): string {
  const safe = min ?? 0;
  const h = Math.floor(Math.abs(safe) / 60);
  const m = String(Math.abs(safe) % 60).padStart(2, "0");
  return `${h}:${m}`;
}

function fmtWorkDays(hundredths: number | null | undefined): string {
  if (hundredths == null) return "—";
  const whole = Math.trunc(hundredths / 100);
  const rem = Math.abs(hundredths % 100);
  return rem === 0 ? String(whole) : `${whole}.${String(rem).padStart(2, "0")}`;
}

function formatLedgerHours(row: PayrollWageLedgerRow): string {
  return [
    fmtMinutes(row.regular_minutes),
    fmtMinutes(row.overtime_minutes),
    fmtMinutes(row.night_minutes),
    fmtMinutes(row.holiday_minutes),
  ].join(" / ");
}

function formatEmployeeLabel(name: string, empNumber: string | null | undefined): string {
  return empNumber ? `${name} (${empNumber})` : name;
}

export function WageLedgerPreview({ report }: { report: PayrollWageLedgerReport }) {
  return (
    <div data-wage-ledger-printable="">
      <StatRow
        label={t("payroll.exports.tab.wageLedger")}
        items={[
          { key: "basis", label: t("payroll.exports.ledger.basis"), value: report.statutory_basis },
          { key: "rows", label: t("payroll.exports.ledger.rows"), value: fmtNumber(report.employee_count) },
          { key: "gross", label: t("payroll.exports.ledger.gross"), value: fmtWon(report.total_gross_won) },
          { key: "ded", label: t("payroll.exports.ledger.deductions"), value: fmtWon(report.total_deductions_won) },
          { key: "net", label: t("payroll.exports.ledger.net"), value: fmtWon(report.total_net_won), tone: "ok" },
        ]}
      />
      <Table<PayrollWageLedgerRow>
        label={t("payroll.exports.tab.wageLedger")}
        rows={report.rows}
        rowId={(row) => row.line_id}
        columns={[
          {
            header: t("payroll.exports.ledger.employee"),
            card: "title",
            rowHeader: true,
            cell: (row) => formatEmployeeLabel(row.employee_name, row.employee_number),
          },
          { header: t("payroll.exports.ledger.maskedId"), card: "fact", cell: (row) => row.birth_date_or_masked_id ?? "—" },
          { header: t("payroll.exports.ledger.hireDate"), card: "fact", cell: (row) => row.hire_date ?? "—" },
          { header: t("payroll.exports.ledger.position"), card: "fact", cell: (row) => row.position ?? "—" },
          { header: t("payroll.exports.ledger.workDays"), card: "fact", cell: (row) => fmtWorkDays(row.work_days_hundredths) },
          {
            header: t("payroll.exports.ledger.hours"),
            card: "fact",
            cell: (row) => <bdi className="num">{formatLedgerHours(row)}</bdi>,
          },
          { header: t("payroll.exports.ledger.gross"), card: "fact", cell: (row) => <bdi className="num">{fmtWon(row.gross_won ?? 0)}</bdi> },
          { header: t("payroll.exports.ledger.deductions"), card: "fact", cell: (row) => <bdi className="num">{fmtWon(row.total_deductions_won ?? 0)}</bdi> },
          { header: t("payroll.exports.ledger.net"), card: "status", cell: (row) => <bdi className="num">{fmtWon(row.net_won ?? 0)}</bdi> },
          { header: t("payroll.exports.ledger.calcBasis"), card: "fact", cell: (row) => row.calculation_basis },
        ]}
      />
    </div>
  );
}

export function BankTransferPreview({ batch }: { batch: PayrollBankTransferBatch }) {
  return (
    <>
      <StatRow
        label={t("payroll.exports.tab.bankTransfer")}
        items={[
          { key: "count", label: t("payroll.exports.bank.transferCount"), value: fmtNumber(batch.transfer_count), tone: "ok" },
          { key: "total", label: t("payroll.exports.bank.totalTransfer"), value: fmtWon(batch.total_transfer_won) },
          { key: "excluded", label: t("payroll.exports.bank.excludedCount"), value: fmtNumber(batch.excluded_count), tone: batch.excluded_count > 0 ? "warn" : undefined },
        ]}
      />
      {batch.items.length > 0 && (
        <Table<PayrollBankTransferItem>
          label={t("payroll.exports.tab.bankTransfer")}
          rows={batch.items}
          rowId={(row) => row.line_id}
          columns={[
            { header: t("payroll.exports.ledger.employee"), card: "title", rowHeader: true, cell: (row) => formatEmployeeLabel(row.employee_name, row.employee_number) },
            { header: t("payroll.exports.gl.department"), card: "fact", cell: (row) => row.department ?? "—" },
            { header: t("payroll.exports.ledger.net"), card: "status", cell: (row) => <bdi className="num">{fmtWon(row.net_pay_won)}</bdi> },
            { header: t("payroll.exports.bank.bankRegistered"), card: "fact", cell: (row) => <Chip tone={row.bank_account_registered ? "ok" : "danger"}>{t(row.bank_account_registered ? "enum.checklistState.DONE" : "enum.checklistState.OPEN")}</Chip> },
          ]}
        />
      )}
      {batch.excluded.length > 0 && (
        <>
          <Banner tone="warn">{t("payroll.exports.bank.exclusionsTitle")}</Banner>
          <Table<PayrollBankTransferExclusion>
            label={t("payroll.exports.bank.exclusionsTitle")}
            rows={batch.excluded}
            rowId={(row) => `${row.line_id}-${row.reason}`}
            columns={[
              { header: t("payroll.exports.ledger.employee"), card: "title", rowHeader: true, cell: (row) => row.employee_name },
              { header: t("payroll.exports.bank.exclusionReason"), card: "status", cell: (row) => <Chip tone="warn">{row.reason}</Chip> },
            ]}
          />
        </>
      )}
    </>
  );
}

export function GlJournalPreview({ report }: { report: PayrollGlJournalReport }) {
  return (
    <>
      <StatRow
        label={t("payroll.exports.tab.glJournal")}
        items={[
          { key: "debit", label: t("payroll.exports.gl.totalDebit"), value: fmtWon(report.total_debit_won) },
          { key: "credit", label: t("payroll.exports.gl.totalCredit"), value: fmtWon(report.total_credit_won) },
          {
            key: "balanced",
            label: t("payroll.status"),
            value: t(report.balanced ? "payroll.exports.gl.balanced" : "payroll.exports.gl.unbalanced"),
            tone: report.balanced ? "ok" : "danger",
          },
        ]}
      />
      <Table<PayrollGlJournalEntry>
        label={t("payroll.exports.tab.glJournal")}
        rows={report.entries}
        rowId={(row) => `${row.line_no}-${row.account_code}`}
        columns={[
          { header: t("payroll.exports.gl.department"), card: "title", rowHeader: true, cell: (row) => row.cost_center },
          { header: t("payroll.exports.gl.accountCode"), card: "fact", cell: (row) => <bdi className="num">{row.account_code}</bdi> },
          { header: t("payroll.exports.gl.accountName"), card: "fact", cell: (row) => row.account_name_ko || row.account_name_en },
          { header: t("payroll.exports.gl.debit"), card: "fact", cell: (row) => (row.debit_won > 0 ? <bdi className="num">{fmtWon(row.debit_won)}</bdi> : "—") },
          { header: t("payroll.exports.gl.credit"), card: "fact", cell: (row) => (row.credit_won > 0 ? <bdi className="num">{fmtWon(row.credit_won)}</bdi> : "—") },
          { header: t("payroll.exports.gl.memo"), card: "fact", cell: (row) => row.description },
        ]}
      />
    </>
  );
}

// SPDX-License-Identifier: LicenseRef-Proprietary
import { t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { Banner } from "../../../ui/banner/banner";
import { maskedAccount } from "../../../lib/pure/bank-account";
import { Chip } from "../../../ui/chip";
import { StatRow } from "../../../ui/key-value/key-value";
import { Table } from "../../../ui/table";
import { codeText } from "../../../lib/code-text";
import type {
  PayrollBankTransferBatch,
  PayrollBankTransferExclusion,
  PayrollBankTransferItem,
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

// An uncalculated line has no amounts: a blank, never a zero paid.
const wonOrDash = (won: number | null | undefined) => (won == null ? "—" : <bdi className="num">{fmtWon(won)}</bdi>);

function ledgerBasis(row: PayrollWageLedgerRow): string {
  const parts = [
    row.wage_source_kind ? codeText(`payroll.run.wageSource.${row.wage_source_kind}`, row.wage_source_kind) : null,
    row.tax_table_version ? t("payroll.exports.ledger.taxTable", { version: row.tax_table_version }) : null,
  ].filter(Boolean);
  return parts.length ? parts.join(" · ") : "—";
}

export function WageLedgerPreview({ report }: { report: PayrollWageLedgerReport }) {
  return (
    <div data-wage-ledger-printable="">
      <StatRow
        label={t("payroll.exports.tab.wageLedger")}
        items={[
          { key: "basis", label: t("payroll.exports.ledger.basis"), value: t("payroll.exports.ledger.statutoryBasis") },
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
            cell: (row) => (
              <>
                {formatEmployeeLabel(row.employee_name, row.employee_number)}
                {row.provisional && <> <Chip tone="warn">{t("payroll.run.provisionalBadge")}</Chip></>}
              </>
            ),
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
          { header: t("payroll.exports.ledger.gross"), card: "fact", cell: (row) => wonOrDash(row.gross_won) },
          { header: t("payroll.exports.ledger.deductions"), card: "fact", cell: (row) => wonOrDash(row.total_deductions_won) },
          {
            header: t("payroll.exports.ledger.net"),
            card: "status",
            cell: (row) => row.net_won == null
              ? <Chip tone="warn">{codeText(`payroll.run.${row.calculation_status}`, row.calculation_status)}</Chip>
              : wonOrDash(row.net_won),
          },
          { header: t("payroll.exports.ledger.calcBasis"), card: "fact", cell: ledgerBasis },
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
            { header: t("payroll.exports.bank.department"), card: "fact", cell: (row) => row.department ?? "—" },
            { header: t("payroll.exports.ledger.net"), card: "status", cell: (row) => <bdi className="num">{fmtWon(row.net_pay_won)}</bdi> },
            { header: t("payroll.exports.bank.account"), card: "fact", cell: (row) => row.bank_name && row.account_last4 ? <bdi className="num">{maskedAccount(row.bank_name, row.account_last4)}</bdi> : "—" },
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
              { header: t("payroll.exports.bank.exclusionReason"), card: "status", cell: (row) => <Chip tone="warn">{codeText(`payroll.exports.bank.reason.${row.reason}`, row.reason)}</Chip> },
            ]}
          />
        </>
      )}
    </>
  );
}

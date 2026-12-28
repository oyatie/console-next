// SPDX-License-Identifier: LicenseRef-Proprietary
import { useState } from "react";
import { t, type MessageId } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { Banner } from "../../../ui/banner/banner";
import { BankDoubt } from "../../../reference/bank/ui/bank-doubt";
import { maskedAccount } from "../../../reference/person/present";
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

// The printed ledger's item columns: every pay item, then every deduction item, so each adds up to its total.
const PAY_ITEMS = [
  ["payroll.run.col.basePay", (row) => row.base_pay_won],
  ["payroll.run.col.overtimePay", (row) => row.overtime_pay_won],
  ["payroll.run.col.mealAllowance", (row) => row.meal_allowance_won],
  ["payroll.run.retroAdjustment", (row) => row.retro_adjustment_won],
  ["payslip.item.otherAllowance", (row) => row.other_allowance_won],
] as const satisfies readonly (readonly [MessageId, (row: PayrollWageLedgerRow) => number | null | undefined])[];
// Item deductions are 0 on a line never calculated; it shows blanks like its total.
const calculatedOnly = (pick: (row: PayrollWageLedgerRow) => number) => (row: PayrollWageLedgerRow) =>
  row.total_deductions_won == null ? null : pick(row);
const DEDUCTION_ITEMS = [
  ["enum.insurer.NPS", calculatedOnly((row) => row.national_pension_won)],
  ["enum.insurer.NHIS", calculatedOnly((row) => row.health_insurance_won)],
  ["payroll.run.col.longTermCare", calculatedOnly((row) => row.long_term_care_won)],
  ["enum.insurer.EI", calculatedOnly((row) => row.employment_insurance_won)],
  ["payroll.run.col.incomeTax", calculatedOnly((row) => row.income_tax_won)],
  ["payroll.run.col.localIncomeTax", calculatedOnly((row) => row.local_income_tax_won)],
  ["payslip.deduction.PROVISIONAL_SETTLEMENT", calculatedOnly((row) => row.provisional_settlement_won)],
  ["payroll.exports.ledger.otherDeductions", calculatedOnly((row) => row.other_deductions_won)],
] as const satisfies readonly (readonly [MessageId, (row: PayrollWageLedgerRow) => number | null])[];

const itemColumns = (items: readonly (readonly [MessageId, (row: PayrollWageLedgerRow) => number | null | undefined])[]) =>
  items.map(([label, pick]) => ({ header: t(label), card: "fact" as const, cell: (row: PayrollWageLedgerRow) => wonOrDash(pick(row)) }));

/** `itemized` adds a column per pay and deduction item: the printed ledger carries them, the sheet preview keeps the totals. */
export function WageLedgerPreview({ report, itemized = false }: { report: PayrollWageLedgerReport; itemized?: boolean }) {
  return (
    <div data-wage-ledger-printable="">
      <StatRow
        label={t("payroll.exports.tab.wageLedger")}
        items={[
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
          ...(itemized ? itemColumns(PAY_ITEMS) : []),
          { header: t("payroll.exports.ledger.gross"), card: "fact", cell: (row) => wonOrDash(row.gross_won) },
          ...(itemized ? itemColumns(DEDUCTION_ITEMS) : []),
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

/** Whose bank needs a look stands first, or alone: the file goes to the bank with the code only, and nobody reads to line 600. */
export function BankTransferPreview({ batch }: { batch: PayrollBankTransferBatch }) {
  const [asked, setAsked] = useState(false);
  const doubtful = batch.items.filter((row) => row.doubt);
  const only = asked && doubtful.length > 0;
  return (
    <>
      <StatRow
        label={t("payroll.exports.tab.bankTransfer")}
        items={[
          { key: "count", label: t("payroll.exports.bank.transferCount"), value: fmtNumber(batch.transfer_count), tone: "ok" },
          { key: "total", label: t("payroll.exports.bank.totalTransfer"), value: fmtWon(batch.total_transfer_won) },
          { key: "excluded", label: t("payroll.exports.bank.excludedCount"), value: fmtNumber(batch.excluded_count), tone: batch.excluded_count > 0 ? "warn" : undefined },
          ...(doubtful.length > 0 ? [{ key: "doubt", label: t("payroll.exports.bank.doubtCount"), value: fmtNumber(doubtful.length), tone: "danger" as const, active: only, onPress: () => setAsked(!only) }] : []),
        ]}
      />
      {batch.items.length > 0 && (
        <Table<PayrollBankTransferItem>
          label={t("payroll.exports.tab.bankTransfer")}
          rows={only ? doubtful : [...doubtful, ...batch.items.filter((row) => !row.doubt)]}
          rowId={(row) => row.line_id}
          columns={[
            { header: t("payroll.exports.ledger.employee"), card: "title", rowHeader: true, cell: (row) => formatEmployeeLabel(row.employee_name, row.employee_number) },
            { header: t("payroll.exports.bank.department"), card: "fact", cell: (row) => row.department ?? "—" },
            { header: t("payroll.exports.ledger.net"), card: "status", cell: (row) => <bdi className="num">{fmtWon(row.net_pay_won)}</bdi> },
            { header: t("payroll.exports.bank.account"), card: "fact", cell: (row) => row.bank_name && row.account_last4 ? <>
              <bdi className="num">{maskedAccount(row.bank_name, row.account_last4)}</bdi>
              {row.doubt && <> <BankDoubt doubt={row.doubt} code={row.bank_code ?? ""} /></>}
            </> : "—" },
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

// SPDX-License-Identifier: LicenseRef-Proprietary
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import type { PayrollBankTransferExclusion, PayrollWageLedgerReport, PayrollWageLedgerRow } from "../api";
import { bankListQuery } from "../../../reference/bank/api";
import { BankTransferPreview, WageLedgerPreview } from "./run-exports-panels";
import { wageLedgerPrintHtml } from "./run-ledger-print";

beforeAll(() => loadCatalog("en"));

const runId = "00000000-0000-4000-8600-000000000011";
const won = (amount: number) => t("payroll.employee.won", { amount: fmtNumber(amount) });
const rowOf = (html: string, name: string) => html.split("</tr>").find((row) => row.includes(name)) ?? "";

const calculated: PayrollWageLedgerRow = {
  line_id: "l1", employee_id: "e1", employee_name: "Kim Calculated", employee_number: "E001",
  birth_date_or_masked_id: "1990-01-**", hire_date: "2024-03-01", position: "Engineer", department: "Platform",
  work_days_hundredths: 2200, regular_minutes: 10560, overtime_minutes: 120, night_minutes: 0, holiday_minutes: 0,
  base_pay_won: 3_200_000, overtime_pay_won: 200_000, meal_allowance_won: 100_000, retro_adjustment_won: 0, other_allowance_won: 0,
  taxable_won: 3_400_000, gross_won: 3_500_000,
  national_pension_won: 150_000, health_insurance_won: 100_000, long_term_care_won: 12_000, employment_insurance_won: 30_000,
  income_tax_won: 98_000, local_income_tax_won: 10_000, provisional_settlement_won: 0, other_deductions_won: 0,
  total_deductions_won: 400_000, net_won: 3_100_000,
  calculation_status: "READY_FOR_REVIEW",
  calculation_basis: "period=2026-10-01..2026-10-31; source=CONTRACT_TERMS; tax_table=2026-02",
  wage_source_kind: "CONTRACT_TERMS", tax_table_version: "2026-02",
  provisional: true, provisional_rate_codes: ["EMPLOYMENT_INSURANCE"],
};
// A line the run never calculated: its amounts are null and its itemized deductions stay 0.
const blocked: PayrollWageLedgerRow = {
  ...calculated, line_id: "l2", employee_id: "e2", employee_name: "Park Blocked", employee_number: "E002",
  base_pay_won: null, overtime_pay_won: null, meal_allowance_won: null, retro_adjustment_won: null, other_allowance_won: null,
  taxable_won: null, gross_won: null, national_pension_won: 0, health_insurance_won: 0, long_term_care_won: 0,
  employment_insurance_won: 0, income_tax_won: 0, local_income_tax_won: 0, total_deductions_won: null, net_won: null,
  calculation_status: "BLOCKED_LEGAL_GATE", calculation_basis: "period=2026-10-01..2026-10-31",
  wage_source_kind: null, tax_table_version: null, provisional: false, provisional_rate_codes: [],
};

const report: PayrollWageLedgerReport = {
  run_id: runId, attribution_month: "2026-10", period_start: "2026-10-01", period_end: "2026-10-31", pay_date: "2026-11-25",
  run_status: "APPROVED", statutory_basis: "Labor Standards Act Art. 48 / Enforcement Decree Art. 27", employee_count: 2,
  total_gross_won: 3_500_000, total_deductions_won: 400_000, total_net_won: 3_100_000, rows: [calculated, blocked],
};

test("the wage ledger cites no law, marks provisional rows and leaves an uncalculated line's amounts blank", () => {
  const html = renderToStaticMarkup(<WageLedgerPreview report={report} />);
  expect(html).not.toMatch(/Art\. ?\d|§ ?\d|Labor Standards Act/);
  expect(html).not.toMatch(/period=|source=|tax_table=/);
  expect(html).toContain("1990-01-**");

  const kim = rowOf(html, "Kim Calculated");
  expect(kim).toContain(t("payroll.run.wageSource.CONTRACT_TERMS"));
  expect(kim).toContain(t("payroll.exports.ledger.taxTable", { version: "2026-02" }));
  expect(kim).toContain(t("payroll.run.provisionalBadge"));
  expect(kim).toContain(won(3_100_000));

  const park = rowOf(html, "Park Blocked");
  expect(park).not.toContain(t("payroll.run.provisionalBadge"));
  expect(park).not.toContain(won(0));
  expect(park.split(">—<")).toHaveLength(4);
  expect(park).toContain(t("payroll.run.BLOCKED_LEGAL_GATE"));
});

test("the printed wage ledger itemizes each pay and deduction item, each under its own header, in order", () => {
  // Every item a distinct amount, so a missing or swapped column cannot pass on another column's value.
  const itemized: PayrollWageLedgerRow = {
    ...calculated, base_pay_won: 3_200_000, overtime_pay_won: 200_000, meal_allowance_won: 100_000, retro_adjustment_won: 25_000,
    other_allowance_won: 50_000, gross_won: 3_575_000, national_pension_won: 150_000, health_insurance_won: 110_000,
    long_term_care_won: 12_000, employment_insurance_won: 30_000, income_tax_won: 98_000, local_income_tax_won: 9_800,
    provisional_settlement_won: -2_950, other_deductions_won: 7_000, total_deductions_won: 413_850, net_won: 3_161_150,
  };
  const html = wageLedgerPrintHtml({ ...report, rows: [itemized, blocked] });
  expect(html).not.toMatch(/Art\. ?\d|§ ?\d|Labor Standards Act/);
  const text = (cell: string) => cell.replace(/<[^>]+>/g, "").trim();
  const headers = [...html.matchAll(/<th scope="col">(.*?)<\/th>/g)].map(([, cell]) => text(cell!));
  const cells = [...rowOf(html, "Kim Calculated").matchAll(/<td[^>]*>(.*?)<\/td>/g)].map(([, cell]) => text(cell!));
  const items: [string, number][] = [
    [t("payroll.run.col.basePay"), 3_200_000], [t("payroll.run.col.overtimePay"), 200_000], [t("payroll.run.col.mealAllowance"), 100_000],
    [t("payroll.run.retroAdjustment"), 25_000], [t("payslip.item.otherAllowance"), 50_000], [t("payroll.exports.ledger.gross"), 3_575_000],
    [t("enum.insurer.NPS"), 150_000], [t("enum.insurer.NHIS"), 110_000], [t("payroll.run.col.longTermCare"), 12_000],
    [t("enum.insurer.EI"), 30_000], [t("payroll.run.col.incomeTax"), 98_000], [t("payroll.run.col.localIncomeTax"), 9_800],
    [t("payslip.deduction.PROVISIONAL_SETTLEMENT"), -2_950], [t("payroll.exports.ledger.otherDeductions"), 7_000],
    [t("payroll.exports.ledger.deductions"), 413_850],
  ];
  // The item columns sit together between the hours and net pay, pay items then gross, deduction items then the total.
  const first = headers.indexOf(t("payroll.run.col.basePay"));
  expect(first).toBe(headers.indexOf(t("payroll.exports.ledger.hours")) + 1);
  expect(headers.slice(first, first + items.length)).toEqual(items.map(([header]) => header));
  expect(headers[first + items.length]).toBe(t("payroll.exports.ledger.net"));
  expect(cells.slice(first, first + items.length)).toEqual(items.map(([, amount]) => text(won(amount))));
  // The uncalculated line prints blanks, never zero amounts.
  expect(rowOf(html, "Park Blocked")).not.toContain(won(0));
});

test("bank exclusions give each reason the server sends in words", () => {
  const reasons = ["OPEN_EXCEPTION", "BLOCKED_OR_UNCALCULATED", "MISSING_BANK_ACCOUNT_ATTESTATION", "NON_POSITIVE_NET_PAY", "MISSING_BANK_ACCOUNT", "UNCONFIRMED_BANK_ACCOUNT", "REPORTED_BANK_ACCOUNT", "NOT_IN_SUBMITTED_FILE"] as const;
  const excluded: PayrollBankTransferExclusion[] = reasons.map((reason, i) => ({ line_id: `x${i}`, employee_id: `e${i}`, employee_name: `Person ${i}`, reason, net_pay_won: null }));
  const client = new QueryClient();
  client.setQueryData(bankListQuery.queryKey, { list: { key: "bank" }, items: [{ code: "081", label: "Present Bank", other_codes: ["005"] }] } as never);
  const html = renderToStaticMarkup(<QueryClientProvider client={client}>
    <BankTransferPreview
      batch={{
        run_id: runId, attribution_month: "2026-10", pay_date: "2026-11-25", run_status: "APPROVED", currency: "KRW",
        batch_reference: "PAY-2026-10", transfer_count: 3, total_transfer_won: 9_300_000, excluded_count: excluded.length,
        items: [{ line_id: "l1", employee_id: "e1", employee_name: "Kim", employee_number: "E001", department: "Platform", net_pay_won: 3_100_000, bank_account_registered: true, bank_name: "Synthetic Bank", account_last4: "6789", payment_memo: "2026-10" },
          { line_id: "l2", employee_id: "e2", employee_name: "Lee", employee_number: "E002", net_pay_won: 3_100_000, bank_account_registered: true, bank_name: "Synthetic Bank", account_last4: "4321", bank_code: "004", doubt: "NAME_DIFFERS", payment_memo: "2026-10" },
          { line_id: "l3", employee_id: "e3", employee_name: "Park", employee_number: "E003", net_pay_won: 3_100_000, bank_account_registered: true, bank_name: "Merged Bank", account_last4: "1111", bank_code: "005", doubt: "UNKNOWN_CODE", payment_memo: "2026-10" }],
        excluded,
      }}
    />
  </QueryClientProvider>);
  // What a reader sees: the row ids keep the code, the text does not.
  const text = html.replace(/<[^>]+>/g, " ");
  for (const reason of reasons) {
    expect(text).not.toContain(reason);
    expect(html).toContain(t(`payroll.exports.bank.reason.${reason}`));
  }
  expect(html).toContain(won(3_100_000));
  expect(html).toContain(t("payroll.exports.bank.department"));
  // The preview names the receiving account by its bank and last four digits only.
  expect(text).toContain("Synthetic Bank ••••6789");
  // The file carries the bank's code alone, so a code that is another bank's is named beside that person only.
  const doubt = t("identifiers.bank.doubt.NAME_DIFFERS", { code: "004" });
  expect(rowOf(html, "Lee")).toContain(doubt);
  expect(rowOf(html, "Kim")).not.toContain(doubt);
  // The code of a bank merged away names the one to ask for.
  expect(rowOf(html, "Park")).toContain(t("identifiers.bank.doubt.other", { code: "005", bank: "Present Bank", now: "081" }));
  // Whoever is doubtful stands first, whatever the file's order.
  expect([...new Set([...html.matchAll(/(Kim|Lee|Park) \(/g)].map(([, name]) => name))]).toEqual(["Lee", "Park", "Kim"]);
});

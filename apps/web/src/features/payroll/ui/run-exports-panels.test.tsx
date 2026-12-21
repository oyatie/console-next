// SPDX-License-Identifier: LicenseRef-Proprietary
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import type { PayrollBankTransferExclusion, PayrollWageLedgerRow } from "../api";
import { BankTransferPreview, WageLedgerPreview } from "./run-exports-panels";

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

test("the wage ledger names its basis in words, marks provisional rows and leaves an uncalculated line's amounts blank", () => {
  const html = renderToStaticMarkup(
    <WageLedgerPreview
      report={{
        run_id: runId, attribution_month: "2026-10", period_start: "2026-10-01", period_end: "2026-10-31", pay_date: "2026-11-25",
        run_status: "APPROVED", statutory_basis: "Labor Standards Act Art. 48 / Enforcement Decree Art. 27", employee_count: 2,
        total_gross_won: 3_500_000, total_deductions_won: 400_000, total_net_won: 3_100_000, rows: [calculated, blocked],
      }}
    />,
  );
  expect(html).toContain(t("payroll.exports.ledger.statutoryBasis"));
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

test("bank exclusions give each reason the server sends in words", () => {
  const reasons = ["OPEN_EXCEPTION", "BLOCKED_OR_UNCALCULATED", "MISSING_BANK_ACCOUNT_ATTESTATION", "NON_POSITIVE_NET_PAY", "MISSING_BANK_ACCOUNT", "UNCONFIRMED_BANK_ACCOUNT"] as const;
  const excluded: PayrollBankTransferExclusion[] = reasons.map((reason, i) => ({ line_id: `x${i}`, employee_id: `e${i}`, employee_name: `Person ${i}`, reason, net_pay_won: null }));
  const html = renderToStaticMarkup(
    <BankTransferPreview
      batch={{
        run_id: runId, attribution_month: "2026-10", pay_date: "2026-11-25", run_status: "APPROVED", currency: "KRW",
        batch_reference: "PAY-2026-10", transfer_count: 1, total_transfer_won: 3_100_000, excluded_count: excluded.length,
        items: [{ line_id: "l1", employee_id: "e1", employee_name: "Kim", employee_number: "E001", department: "Platform", net_pay_won: 3_100_000, bank_account_registered: true, bank_name: "Synthetic Bank", account_last4: "6789", payment_memo: "2026-10" }],
        excluded,
      }}
    />,
  );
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
});

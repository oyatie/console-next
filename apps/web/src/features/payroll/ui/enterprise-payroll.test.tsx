// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import {
  createPayrollRetroAdjustment,
  downloadPayrollBankTransferCsv,
  downloadPayrollGlJournalCsv,
  downloadPayrollWageLedger,
  fetchPayrollBankTransfer,
  fetchPayrollGlJournal,
  fetchPayrollWageLedger,
  payrollRetroAdjustmentsQuery,
} from "../api";
import type { PayrollLineSummary, PayrollRunDetail } from "../domain/run-register";
import { RunPayslipPreview } from "./run-console-preview";
import { BankTransferPreview, GlJournalPreview, WageLedgerPreview } from "./run-exports-panels";
import { RunExportsSheet } from "./run-exports-sheet";
import { RunRetroSheet } from "./run-retro-sheet";

const getMock = vi.hoisted(() => vi.fn());
const postMock = vi.hoisted(() => vi.fn());
vi.mock("@console/api", async (original) => ({
  ...(await original<typeof import("@console/api")>()),
  api: { GET: getMock, POST: postMock },
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: unknown; to: string }) => <span data-href={to}>{children as never}</span>,
  useRouter: () => undefined,
}));
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: ({ title, children, actions }: { title: string; children: unknown; actions?: unknown }) => (
    <section data-sheet-title={title}><h2>{title}</h2>{children as never}{actions as never}</section>
  ),
}));

beforeAll(() => loadCatalog("en"));
afterEach(() => {
  getMock.mockReset();
  postMock.mockReset();
});

const runId = "00000000-0000-4000-8600-000000000011";
const wrap = (node: ReactElement) =>
  renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>);

const sampleDetail: PayrollRunDetail = {
  run: {
    id: runId,
    legal_entity_id: "00000000-0000-4000-8100-000000000001",
    pay_group_id: "00000000-0000-4000-8500-000000000001",
    kind: "REGULAR",
    attribution_month: "2026-10",
    pay_date: "2026-11-25",
    period_start: "2026-10-01",
    period_end: "2026-10-31",
    variable_period_start: "2026-09-16",
    variable_period_end: "2026-10-15",
    source_label: "2026-10",
    status: "APPROVED",
    calculation_enabled: true,
    created_at: "2026-11-10T09:00:00Z",
    updated_at: "2026-11-10T09:00:00Z",
  },
  legal_basis: {},
  source_summary: {},
  lines: [],
  lines_total: 1,
  lines_limit: 50,
  lines_offset: 0,
  exceptions_open: 0,
  exceptions_total: 0,
  missing_bank_account_count: 0,
  calculation: null,
  disbursement: null,
  payslip_delivery: null,
};

test("retro and statutory export API helpers target expected endpoints and export_purpose", async () => {
  getMock.mockResolvedValueOnce({ data: { run_id: runId, items: [], total_delta_gross_won: 0 }, response: new Response() });
  await payrollRetroAdjustmentsQuery(runId).queryFn();
  expect(getMock).toHaveBeenLastCalledWith("/api/v1/payroll/runs/{id}/retro-adjustments", { params: { path: { id: runId } } });

  postMock.mockResolvedValueOnce({ data: { id: "r1" }, response: new Response() });
  await createPayrollRetroAdjustment(
    runId,
    { employee_id: "emp-1", source_period: "2026-09", reason: "Backpay", delta_base_won: 100_000, delta_overtime_won: 0, delta_taxable_won: 0, delta_nontaxable_won: 0 },
    "idem-retro-1",
  );
  expect(postMock).toHaveBeenLastCalledWith("/api/v1/payroll/runs/{id}/retro-adjustments", {
    params: { path: { id: runId } },
    headers: { "idempotency-key": "idem-retro-1" },
    body: { employee_id: "emp-1", source_period: "2026-09", reason: "Backpay", delta_base_won: 100_000, delta_overtime_won: 0, delta_taxable_won: 0, delta_nontaxable_won: 0 },
  });

  getMock.mockResolvedValueOnce({ data: { run_id: runId, rows: [] }, response: new Response() });
  await fetchPayrollWageLedger(runId, "Monthly statutory audit");
  expect(getMock).toHaveBeenLastCalledWith("/api/v1/payroll/runs/{id}/wage-ledger", {
    params: { path: { id: runId }, query: { format: "json", export_purpose: "Monthly statutory audit" } },
  });

  const csvHeaders = new Headers({ "content-disposition": 'attachment; filename="wage-ledger-2026-10.xlsx"' });
  getMock.mockResolvedValueOnce({ data: new Blob(["ok"]), response: new Response(null, { headers: csvHeaders }) });
  const xlsx = await downloadPayrollWageLedger(runId, "xlsx", "Filing");
  expect(xlsx.filename).toBe("wage-ledger-2026-10.xlsx");

  getMock.mockResolvedValueOnce({ data: { run_id: runId, transfers: [], exclusions: [] }, response: new Response() });
  await fetchPayrollBankTransfer(runId, "Bank upload");
  expect(getMock).toHaveBeenLastCalledWith("/api/v1/payroll/runs/{id}/bank-transfer-export", {
    params: { path: { id: runId }, query: { format: "json", export_purpose: "Bank upload" } },
  });

  getMock.mockResolvedValueOnce({ data: new Blob(["csv"]), response: new Response() });
  await downloadPayrollBankTransferCsv(runId, "Bank upload");
  expect(getMock).toHaveBeenLastCalledWith("/api/v1/payroll/runs/{id}/bank-transfer-export", {
    params: { path: { id: runId }, query: { format: "csv", export_purpose: "Bank upload" } },
    parseAs: "blob",
  });

  getMock.mockResolvedValueOnce({ data: { run_id: runId, entries: [], balanced: true }, response: new Response() });
  await fetchPayrollGlJournal(runId, "Month close");
  expect(getMock).toHaveBeenLastCalledWith("/api/v1/payroll/runs/{id}/gl-journal-export", {
    params: { path: { id: runId }, query: { format: "json", export_purpose: "Month close" } },
  });

  getMock.mockResolvedValueOnce({ data: new Blob(["gl"]), response: new Response() });
  await downloadPayrollGlJournalCsv(runId, "Month close");
  expect(getMock).toHaveBeenLastCalledWith("/api/v1/payroll/runs/{id}/gl-journal-export", {
    params: { path: { id: runId }, query: { format: "csv", export_purpose: "Month close" } },
    parseAs: "blob",
  });
});

test("WageLedgerPreview, BankTransferPreview, and GlJournalPreview render statutory & accounting data", () => {
  const ledgerHtml = renderToStaticMarkup(
    <WageLedgerPreview
      report={{
        run_id: runId,
        attribution_month: "2026-10",
        period_start: "2026-10-01",
        period_end: "2026-10-31",
        pay_date: "2026-11-25",
        run_status: "APPROVED",
        statutory_basis: "LSA Art.48",
        employee_count: 1,
        total_gross_won: 3_500_000,
        total_deductions_won: 400_000,
        total_net_won: 3_100_000,
        rows: [
          {
            line_id: "l1",
            employee_id: "e1",
            employee_name: "Kim",
            employee_number: "E001",
            birth_date_or_masked_id: "1990-01-**",
            hire_date: "2024-03-01",
            position: "Engineer",
            department: "Platform",
            work_days_hundredths: 2200,
            regular_minutes: 10560,
            overtime_minutes: 120,
            night_minutes: 0,
            holiday_minutes: 0,
            base_pay_won: 3_200_000,
            overtime_pay_won: 200_000,
            meal_allowance_won: 100_000,
            retro_adjustment_won: 0,
            other_allowance_won: 0,
            taxable_won: 3_400_000,
            gross_won: 3_500_000,
            national_pension_won: 150_000,
            health_insurance_won: 100_000,
            long_term_care_won: 12_000,
            employment_insurance_won: 30_000,
            income_tax_won: 98_000,
            local_income_tax_won: 10_000,
            total_deductions_won: 400_000,
            net_won: 3_100_000,
            calculation_status: "READY_FOR_REVIEW",
            calculation_basis: "CONTRACT_TERMS",
          },
        ],
      }}
    />,
  );
  expect(ledgerHtml).toContain("LSA Art.48");
  expect(ledgerHtml).toContain("1990-01-**");
  expect(ledgerHtml).toContain("3,100,000");

  const bankHtml = renderToStaticMarkup(
    <BankTransferPreview
      batch={{
        run_id: runId,
        attribution_month: "2026-10",
        pay_date: "2026-11-25",
        run_status: "APPROVED",
        currency: "KRW",
        batch_reference: "PAY-2026-10",
        transfer_count: 1,
        total_transfer_won: 3_100_000,
        excluded_count: 1,
        items: [{ line_id: "l1", employee_id: "e1", employee_name: "Kim", employee_number: "E001", department: "Platform", net_pay_won: 3_100_000, bank_account_registered: true, payment_memo: "2026-10" }],
        excluded: [{ line_id: "l2", employee_id: "e2", employee_name: "Park", reason: "HELD_EXCEPTION" }],
      }}
    />,
  );
  expect(bankHtml).toContain("HELD_EXCEPTION");
  expect(bankHtml).toContain("3,100,000");

  const glHtml = renderToStaticMarkup(
    <GlJournalPreview
      report={{
        run_id: runId,
        attribution_month: "2026-10",
        period_start: "2026-10-01",
        period_end: "2026-10-31",
        pay_date: "2026-11-25",
        run_status: "APPROVED",
        currency: "KRW",
        line_count: 2,
        total_debit_won: 3_500_000,
        total_credit_won: 3_500_000,
        balanced: true,
        entries: [
          { line_no: 1, cost_center: "Platform", account_code: "5100", account_name_ko: "Salaries Expense", account_name_en: "Salaries Expense", debit_won: 3_500_000, credit_won: 0, description: "2026-10" },
          { line_no: 2, cost_center: "Platform", account_code: "2100", account_name_ko: "Wages Payable", account_name_en: "Wages Payable", debit_won: 0, credit_won: 3_500_000, description: "2026-10" },
        ],
      }}
    />,
  );
  expect(glHtml).toContain(t("payroll.exports.gl.balanced"));
  expect(glHtml).toContain("5100");
});

test("RunExportsSheet, RunRetroSheet, and RunPayslipPreview render retro and contract provenance", () => {
  const exportsHtml = wrap(
    <RunExportsSheet detail={sampleDetail} entityLabel="Entity A" visibleLines={[]} onClose={() => {}} />,
  );
  expect(exportsHtml).toContain(t("payroll.exports.title").replaceAll("&", "&amp;"));
  expect(exportsHtml).toContain(t("uiSheet.close"));
  expect(exportsHtml).toContain(t("payroll.exports.tab.wageLedger"));
  expect(exportsHtml).toContain(t("payroll.exports.tab.bankTransfer"));
  expect(exportsHtml).toContain(t("payroll.exports.tab.glJournal"));

  const retroHtml = wrap(<RunRetroSheet detail={sampleDetail} lines={[]} onClose={() => {}} />);
  expect(retroHtml).toContain(t("payroll.retro.title"));
  expect(retroHtml).toContain(t("payroll.retro.lockedStatus"));

  const lineWithRetro = {
    id: "l1",
    employee_id: "e1",
    employee_display_name: "Kim",
    employee_company: "Entity A",
    work_days: 22,
    overtime_hours: 0,
    leave_used: 0,
    gross_pay_source_present: true,
    net_pay_source_present: true,
    bank_account_registered: true,
    nts_tax_row_status: "VERIFIED_SOURCE_ROW",
    calculation_status: "READY_FOR_REVIEW",
    blockers: [],
    base_pay_won: 3_000_000,
    retro_adjustment_won: 150_000,
    wage_source_kind: "CONTRACT_TERMS",
    gross_won: 3_150_000,
    deductions: [],
    total_deductions_won: 0,
    net_won: 3_150_000,
  } as unknown as PayrollLineSummary;
  const previewHtml = wrap(<RunPayslipPreview detail={sampleDetail} line={lineWithRetro} />);
  expect(previewHtml).toContain(t("payroll.run.retroAdjustment"));
  expect(previewHtml).toContain("150,000");
  expect(previewHtml).toContain(t("payroll.run.wageSource.CONTRACT_TERMS"));
});

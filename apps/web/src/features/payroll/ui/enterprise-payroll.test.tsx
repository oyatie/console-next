// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import {
  createPayrollRetroAdjustment,
  downloadPayrollBankTransfer,
  downloadPayrollWageLedger,
  exportRefusal,
  fetchPayrollBankTransfer,
  fetchPayrollWageLedger,
  payrollProvisionalSettlementQuery,
  payrollRetroAdjustmentsQuery,
} from "../api";
import { retroRequest } from "../domain/retro-form";
import type { PayrollLineSummary, PayrollRunDetail } from "../domain/run-register";
import { RunPayslipPreview } from "./run-console-preview";
import { RunActionSheets } from "./run-console-sheets";
import { RunExportsSheet } from "./run-exports-sheet";
import { RunRetroSheet } from "./run-retro-sheet";

const getMock = vi.hoisted(() => vi.fn());
const postMock = vi.hoisted(() => vi.fn());
const toggleState = vi.hoisted(() => ({ exports: false }));

vi.mock("@console/api", async (original) => ({
  ...(await original<typeof import("@console/api")>()),
  api: { GET: getMock, POST: postMock },
}));
vi.mock("../../../lib/release-toggles", () => ({
  useReleaseToggle: (name: string) => (name === "payroll-exports" ? toggleState.exports : false),
}));
vi.mock("@tanstack/react-router", () => ({
  Link: ({ children, to }: { children: unknown; to: string }) => <span data-href={to}>{children as never}</span>,
  useRouter: () => undefined,
}));
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: ({ open, title, children, actions }: { open?: boolean; title: string; children: unknown; actions?: unknown }) =>
    open === false ? null : (
      <section data-sheet-title={title}><h2>{title}</h2>{children as never}{actions as never}</section>
    ),
}));

beforeAll(() => loadCatalog("en"));
afterEach(() => {
  getMock.mockReset();
  postMock.mockReset();
  toggleState.exports = false;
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

  getMock.mockResolvedValueOnce({ data: { run_id: runId, items: [], total_net_delta_won: 0 }, response: new Response() });
  await payrollProvisionalSettlementQuery(runId).queryFn();
  expect(getMock).toHaveBeenLastCalledWith("/api/v1/payroll/runs/{id}/provisional-settlement", { params: { path: { id: runId } } });

  postMock.mockResolvedValueOnce({ data: { id: "r1" }, response: new Response() });
  await createPayrollRetroAdjustment(
    runId,
    { employee_id: "emp-1", adjustment_kind: "RETRO", source_period: "2026-09", reason: "Backpay", delta_base_won: 100_000, delta_overtime_won: 0, delta_other_taxable_won: 0, delta_nontaxable_won: 0 },
    "idem-retro-1",
  );
  expect(postMock).toHaveBeenLastCalledWith("/api/v1/payroll/runs/{id}/retro-adjustments", {
    params: { path: { id: runId } },
    headers: { "idempotency-key": "idem-retro-1" },
    body: { employee_id: "emp-1", adjustment_kind: "RETRO", source_period: "2026-09", reason: "Backpay", delta_base_won: 100_000, delta_overtime_won: 0, delta_other_taxable_won: 0, delta_nontaxable_won: 0 },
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

  for (const format of ["csv", "xlsx"] as const) {
    getMock.mockResolvedValueOnce({ data: new Blob([format]), response: new Response() });
    const file = await downloadPayrollBankTransfer(runId, format, "Bank upload");
    expect(getMock).toHaveBeenLastCalledWith("/api/v1/payroll/runs/{id}/bank-transfer-export", {
      params: { path: { id: runId }, query: { format, export_purpose: "Bank upload" } },
      parseAs: "blob",
    });
    expect(file.filename).toBe(`bank-transfer-batch.${format}`);
  }
});

test("a second bank file for a run already sent to the bank is refused in words; other refusals fall through", () => {
  expect(exportRefusal("bank_transfer_already_submitted")).toBe(t("payroll.exports.error.bank_transfer_already_submitted"));
  expect(exportRefusal("forbidden")).toBeUndefined();
});

test("RunExportsSheet, RunRetroSheet, RunActionSheets gating, and RunPayslipPreview render cleanly", () => {
  const exportsHtml = wrap(
    <RunExportsSheet detail={sampleDetail} entityLabel="Entity A" visibleLines={[]} onClose={() => {}} />,
  );
  expect(exportsHtml).toContain(t("payroll.exports.title").replaceAll("&", "&amp;"));
  expect(exportsHtml).toContain(t("uiSheet.close"));
  expect(exportsHtml).toContain(t("payroll.exports.tab.wageLedger"));
  expect(exportsHtml).toContain(t("payroll.exports.tab.bankTransfer"));
  expect(exportsHtml).not.toContain("GL journal");

  const draftExportsHtml = wrap(
    <RunExportsSheet
      detail={{ ...sampleDetail, run: { ...sampleDetail.run, status: "CALCULATED" } }}
      entityLabel="Entity A"
      visibleLines={[]}
      onClose={() => {}}
    />,
  );
  expect(draftExportsHtml).toContain(t("payroll.exports.ledger.approvedOnly"));

  const gatedOffHtml = wrap(
    <RunActionSheets
      detail={sampleDetail}
      entityLabel="Entity A"
      visibleLines={[]}
      exportOpen
      onCloseExport={() => {}}
    />,
  );
  expect(gatedOffHtml).toContain(t("payroll.run.exportSheetTitle"));

  const retroHtml = wrap(<RunRetroSheet detail={sampleDetail} onClose={() => {}} />);
  expect(retroHtml).toContain(t("payroll.retro.title"));
  expect(retroHtml).toContain(t("payroll.retro.lockedStatus"));

  const lineWithRetroAndProvisional = {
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
    provisional: true,
    provisional_rate_codes: ["LONG_TERM_CARE"],
    gross_won: 3_150_000,
    deductions: [],
    total_deductions_won: 0,
    net_won: 3_150_000,
  } as unknown as PayrollLineSummary;
  const previewHtml = wrap(<RunPayslipPreview detail={sampleDetail} line={lineWithRetroAndProvisional} />);
  expect(previewHtml).toContain(t("payroll.run.retroAdjustment"));
  expect(previewHtml).toContain("150,000");
  expect(previewHtml).toContain(t("payroll.run.wageSource.CONTRACT_TERMS"));
  expect(previewHtml).toContain(t("payroll.run.provisionalBadge"));
  expect(previewHtml).toContain(t("payroll.run.provisionalNotice"));
});

test("a retro request sends every taxable component as entered and its gross delta adds all four", () => {
  const draft = {
    employeeId: "00000000-0000-4000-8700-000000000001",
    kind: "RETRO" as const,
    sourcePeriod: " 2026-09 ",
    sourcePeriodEnd: "2026-10",
    reason: " Backdated raise ",
    base: "200,000",
    overtime: "50000",
    otherTaxable: "30,000",
    nontaxable: "-10,000",
  };
  expect(retroRequest(draft)).toEqual({
    grossWon: 270_000,
    body: {
      employee_id: draft.employeeId,
      adjustment_kind: "RETRO",
      source_period: "2026-09",
      source_period_end: "2026-10",
      reason: "Backdated raise",
      delta_base_won: 200_000,
      delta_overtime_won: 50_000,
      delta_other_taxable_won: 30_000,
      delta_nontaxable_won: -10_000,
    },
  });
  expect(retroRequest({ ...draft, employeeId: "" })).toEqual({ grossWon: 270_000, body: null });
  // Retro pay states the months it covers, last no earlier than first.
  expect(retroRequest({ ...draft, sourcePeriodEnd: "" }).body).toBeNull();
  expect(retroRequest({ ...draft, sourcePeriodEnd: "2026-08" }).body).toBeNull();
  expect(retroRequest({ ...draft, base: "2O0" })).toEqual({ grossWon: null, body: null });
  expect(retroRequest({ ...draft, base: "0", overtime: "", otherTaxable: "0", nontaxable: "0" })).toEqual({ grossWon: 0, body: null });
  // A settlement's amount is the server's: the request carries a zero delta whatever was typed.
  expect(retroRequest({ ...draft, kind: "PROVISIONAL_SETTLEMENT" })).toEqual({
    grossWon: null,
    body: {
      employee_id: draft.employeeId, adjustment_kind: "PROVISIONAL_SETTLEMENT", source_period: "2026-09", reason: "Backdated raise",
      delta_base_won: 0, delta_overtime_won: 0, delta_other_taxable_won: 0, delta_nontaxable_won: 0,
    },
  });

  const editable = wrap(
    <RunRetroSheet detail={{ ...sampleDetail, run: { ...sampleDetail.run, status: "CALCULATED" }, can_record_retro: true }} onClose={() => {}} />,
  );
  expect(editable).toContain(t("payroll.retro.grossPreview"));
  expect(editable).toContain(t("payroll.retro.deltaTaxable"));

  // December's work paid in January: the month offered is one the run takes, December's.
  const january = { ...sampleDetail.run, attribution_month: "2027-01", period_start: "2026-12-01", period_end: "2026-12-31" };
  const arrears = wrap(<RunRetroSheet detail={{ ...sampleDetail, run: january, can_record_retro: true }} onClose={() => {}} />);
  expect(arrears).toContain('value="2026-12"');
  expect(arrears).not.toContain('value="2027-01"');
});

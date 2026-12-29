// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeAll, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { operationAccess } from "../../../reference/authz/domain/operation-access";
import { requirementText } from "../../../reference/authz/present";
import { commitLabel } from "../../../ui/composer/actions";
import type { PayrollProvisionalSettlementReport } from "../api";
import type { PayrollLineSummary, PayrollRunDetail } from "../domain/run-register";
import { RunActionSheets } from "./run-console-sheets";
import { RunExportsSheet } from "./run-exports-sheet";
import { RunLifecycleSheet } from "./run-lifecycle-sheets";
import { RunRetroSheet } from "./run-retro-sheet";

const reads = vi.hoisted(() => new Map<string, unknown>());
vi.mock("@tanstack/react-query", async (original) => ({
  ...(await original<typeof import("@tanstack/react-query")>()),
  useQuery: (await import("../../../lib/read-test-helpers")).answerReads(reads),
}));
vi.mock("@tanstack/react-router", () => ({ useRouter: () => undefined }));
vi.mock("../../../ui/sheet/sheet", () => ({
  Sheet: ({ title, children, consequence, actions }: { title: string; children: unknown; consequence?: unknown; actions?: unknown }) => (
    <section data-sheet-title={title}><h2>{title}</h2>{children as never}<p>{consequence as never}</p>{actions as never}</section>
  ),
}));
// Every tab's panel at once, so one render shows each download's state.
vi.mock("../../../ui/tabs/tabs", () => ({
  Tabs: ({ items, children }: { items: { id: string }[]; children: (id: string) => unknown }) => (
    <>{items.map((item) => <div key={item.id}>{children(item.id) as never}</div>)}</>
  ),
}));

beforeAll(() => loadCatalog("en"));
afterEach(() => reads.clear());

const wrap = (node: ReactElement) =>
  renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}>{node}</QueryClientProvider>);

// One synthetic run for both sheets; each test sets the status it needs.
const sampleDetail: PayrollRunDetail = {
  run: {
    id: "00000000-0000-4000-8600-000000000021", legal_entity_id: "00000000-0000-4000-8100-000000000002", pay_group_id: "00000000-0000-4000-8500-000000000002",
    kind: "REGULAR", attribution_month: "2026-11", pay_date: "2026-12-24", period_start: "2026-11-01", period_end: "2026-11-30",
    variable_period_start: "2026-10-16", variable_period_end: "2026-11-15", source_label: "2026-11", status: "CALCULATED",
    calculation_enabled: true, created_at: "2026-12-01T09:00:00Z", updated_at: "2026-12-01T09:00:00Z",
  },
  legal_basis: {}, source_summary: {}, lines: [], lines_total: 1, lines_limit: 50, lines_offset: 0,
  exceptions_open: 0, exceptions_total: 0, missing_bank_account_count: 0, calculation: null, disbursement: null, payslip_delivery: null,
  can_record_retro: true,
};

const recorded = (status: NonNullable<PayrollRunDetail["disbursement"]>["status"]): PayrollRunDetail => ({
  ...sampleDetail, run: { ...sampleDetail.run, status: status === "PAID" ? "PAID" : "DISBURSEMENT_SCHEDULED" },
  disbursement: { id: "d", run_id: sampleDetail.run.id, scheduled_at: "2026-12-24T00:00:00Z", status, attested_by: null, attested_at: null, reason: null,
    created_at: "2026-12-20T00:00:00Z", updated_at: "2026-12-20T00:00:00Z", outstanding_won: null },
});

const grant = (level: "view" | "edit" | "export", domain = "pay") => ({
  grant_id: `grant-${domain}-${level}`, role_name_ko: "synthetic", domain, level, enforcement: "ENFORCED", scope: { kind: "TENANT" },
});
const renderExports = (levels: ("view" | "edit" | "export")[] | null, bankExport = false) => {
  if (levels) reads.set("/api/v1/access/me", { is_ops: false, entries: [...levels.map((l) => grant(l)), ...(bankExport ? [grant("export", "bank")] : [])] });
  const approved = { ...sampleDetail, run: { ...sampleDetail.run, status: "APPROVED" as const } };
  const html = wrap(<RunExportsSheet detail={approved} entityLabel="Entity A" visibleLines={[]} onClose={() => {}} />);
  reads.clear();
  return html;
};

test("a run with a held line needs a check and says why it cannot be submitted yet", () => {
  const sheet = (kind: "calculate" | "submit", held: number) => wrap(<RunLifecycleSheet kind={kind} runHeadcount={2} bankHoldCount={0} onClose={() => {}}
    detail={{ ...sampleDetail, run: { ...sampleDetail.run, status: "CALCULATED" }, calculation: held === 2 ? null : { version: 1, calculated_at: "2026-12-01T09:00:00Z", calculated_lines: 2 - held, blocked_lines: held, payable: false,
      kernel_rate_table: "kr-2026", total_gross_won: null, total_deductions_won: null, total_net_won: null } }} />);
  const [needsCheck, clear, note] = [t("payroll.run.attentionChip", { count: 1 }), `>${t("payroll.run.bankRegistered")}<`, t("payroll.run.attentionNote")];
  for (const kind of ["calculate", "submit"] as const) {
    expect(sheet(kind, 1)).toContain(needsCheck);
    expect(sheet(kind, 1)).not.toContain(clear);
    expect(sheet(kind, 0)).toContain(clear);
  }
  // Recalculating is how the line is fixed, so only the submission waits.
  expect(sheet("submit", 1)).toContain(note);
  expect(sheet("calculate", 1)).not.toContain(note);
  expect(sheet("submit", 0)).not.toContain(note);
  // With every line held, the server sends no calculation.
  expect(sheet("submit", 2)).toContain(t("payroll.run.attentionChip", { count: 2 }));
  expect(sheet("submit", 2)).toContain(note);
});

test("signed retro deltas take a text keypad that offers the minus sign", () => {
  const html = wrap(
    <RunRetroSheet detail={{ ...sampleDetail, run: { ...sampleDetail.run, status: "CALCULATED" } }} onClose={() => {}} />,
  );
  expect(html.split('inputMode="text" pattern="-?[0-9,]*"')).toHaveLength(5);
  expect(html).not.toContain('inputMode="numeric"');
});

test("the retro form opens when the server says the run takes adjustments and its lock names no status codes", () => {
  const open = wrap(<RunRetroSheet detail={{ ...sampleDetail, run: { ...sampleDetail.run, status: "SUBMITTED" }, can_record_retro: true }} onClose={() => {}} />);
  expect(open).toContain(t("payroll.retro.grossPreview"));
  expect(open).not.toContain(t("payroll.retro.lockedStatus"));
  // An older server that sends no flag leaves the form locked rather than guessing from the status.
  for (const flag of [false, undefined]) {
    const html = wrap(<RunRetroSheet detail={{ ...sampleDetail, run: { ...sampleDetail.run, status: "CALCULATED" }, can_record_retro: flag }} onClose={() => {}} />);
    expect(html, String(flag)).toContain(t("payroll.retro.lockedStatus"));
  }
  expect(t("payroll.retro.lockedStatus")).not.toMatch(/[A-Z]{2,}_[A-Z]|STAGED|CALCULATED/);
});

test("the retro sheet finds people through the run's server search and starts with nobody chosen", () => {
  const onPage = { id: "l1", employee_id: "e1", employee_display_name: "Kim Onpage", employee_number: "E001", blockers: [] } as unknown as PayrollLineSummary;
  const html = wrap(
    <RunRetroSheet detail={{ ...sampleDetail, run: { ...sampleDetail.run, status: "CALCULATED" }, lines: [onPage] }} onClose={() => {}} />,
  );
  expect(html).toContain(t("payroll.retro.employeeSearch"));
  expect(html).toContain('type="search"');
  expect(html).toContain(`<option value="" disabled="" selected="">${t("payroll.retro.employeePlaceholder")}</option>`);
  expect(html).not.toContain("Kim Onpage");
  expect(html).toContain(t("payroll.retro.missingFields"));
});

test("the sheet offers a retro or a provisional settlement and names who the settlement report left out", () => {
  const report: PayrollProvisionalSettlementReport = {
    run_id: sampleDetail.run.id, source_period: "2026-10", rates_confirmed: false, pending_provisional_rate_codes: ["LONG_TERM_CARE"],
    total_provisional_won: 0, total_confirmed_won: 0, total_delta_won: 0, total_net_delta_won: 0, items: [],
    unavailable: [
      { employee_id: "e1", employee_display_name: "Lee Notrecorded", reason: "CALCULATION_INPUTS_NOT_RECORDED" },
      { employee_id: "e2", employee_display_name: "Park Failed", reason: "RECOMPUTE_FAILED" },
    ],
  };
  reads.set("/api/v1/payroll/runs/{id}/provisional-settlement", report);
  const html = wrap(<RunRetroSheet detail={sampleDetail} onClose={() => {}} />);
  expect(html).toContain(t("payroll.retro.kind"));
  expect(html).toContain(`<option value="RETRO" selected="">${t("payroll.retro.kind.RETRO")}</option>`);
  expect(html).toContain(`<option value="PROVISIONAL_SETTLEMENT">${t("payroll.retro.kind.PROVISIONAL_SETTLEMENT")}</option>`);
  expect(html).toContain("Lee Notrecorded");
  expect(html).toContain(t("payroll.retro.unavailable.CALCULATION_INPUTS_NOT_RECORDED"));
  expect(html).toContain("Park Failed");
  expect(html).toContain(t("payroll.retro.unavailable.RECOMPUTE_FAILED"));
});

test("the sheet totals retro pay apart from settlements, names nobody by an id and offers each adjustment's withdrawal once", () => {
  const row = (id: string, kind: "RETRO" | "PROVISIONAL_SETTLEMENT", won: number, extra: object = {}) => ({
    id, run_id: sampleDetail.run.id, employee_id: "00000000-0000-4000-8700-000000000009", adjustment_kind: kind,
    employee_display_name: "Kim Synthetic", employee_number: "E-1001", source_period: "2026-10", reason: "Synthetic",
    delta_base_won: won, delta_overtime_won: 0, delta_other_taxable_won: 0, delta_nontaxable_won: 0, total_gross_delta_won: won,
    created_by: "00000000-0000-4000-8700-000000000010", created_at: "2026-12-01T09:00:00Z", ...extra,
  });
  reads.set("/api/v1/payroll/runs/{id}/retro-adjustments", {
    run_id: sampleDetail.run.id, total: 4,
    items: [
      row("00000000-0000-4000-8800-000000000001", "RETRO", 500_000),
      row("00000000-0000-4000-8800-000000000002", "PROVISIONAL_SETTLEMENT", 3_000),
      row("00000000-0000-4000-8800-000000000003", "RETRO", 70_000, { employee_display_name: "", withdrawn: true }),
      row("00000000-0000-4000-8800-000000000004", "RETRO", -70_000, {
        employee_display_name: "", employee_number: null, withdraws_adjustment_id: "00000000-0000-4000-8800-000000000003",
      }),
    ],
  });
  const html = wrap(<RunRetroSheet detail={sampleDetail} onClose={() => {}} />);
  const won = (amount: number) => t("payroll.employee.won", { amount: amount.toLocaleString("en-US") });
  expect(html).toContain(won(500_000));
  expect(html).not.toContain(won(503_000));
  expect(html).toContain(t("payroll.retro.settlementTotal"));
  expect(html).toContain(t("payroll.retro.personNumberOnly", { number: "E-1001" }));
  expect(html).toContain(t("payroll.retro.personErased"));
  expect(html).not.toContain("00000000-0000-4000-8700-000000000009");
  expect(html).toContain(t("payroll.retro.withdrawn"));
  expect(html).toContain(t("payroll.retro.withdrawal"));
  // Only the two live adjustments offer a withdrawal.
  expect(html.split(`>${t("payroll.retro.withdraw")}<`).length - 1).toBe(2);
});

test("a kind or a left-out reason this client does not know reads as unknown, never as its code", () => {
  reads.set("/api/v1/payroll/runs/{id}/retro-adjustments", {
    run_id: sampleDetail.run.id, total: 1,
    items: [{
      id: "00000000-0000-4000-8800-000000000011", run_id: sampleDetail.run.id, employee_id: "00000000-0000-4000-8700-000000000009",
      adjustment_kind: "FUTURE_KIND", employee_display_name: "Kim Synthetic", employee_number: null, source_period: "2026-10", reason: "Synthetic",
      delta_base_won: 1_000, delta_overtime_won: 0, delta_other_taxable_won: 0, delta_nontaxable_won: 0, total_gross_delta_won: 1_000,
      created_by: "00000000-0000-4000-8700-000000000010", created_at: "2026-12-01T09:00:00Z",
    }],
  });
  reads.set("/api/v1/payroll/runs/{id}/provisional-settlement", {
    run_id: sampleDetail.run.id, source_period: "2026-10", rates_confirmed: false, pending_provisional_rate_codes: [],
    total_provisional_won: 0, total_confirmed_won: 0, total_delta_won: 0, total_net_delta_won: 0, items: [],
    unavailable: [{ employee_id: null, employee_display_name: "Lee Synthetic", reason: "FUTURE_REASON" }],
  });
  const html = wrap(<RunRetroSheet detail={sampleDetail} onClose={() => {}} />);
  // Shown text only: a row key may carry the code.
  expect(html).not.toMatch(/>[^<]*FUTURE_(KIND|REASON)/);
  expect(html.split(`>${t("enum.unknown")}<`).length - 1).toBe(2);
  // A kind the request cannot name is not offered for withdrawal.
  expect(html).not.toContain(`>${t("payroll.retro.withdraw")}<`);
});

test("statutory and bank downloads name the export grant the account lacks", () => {
  const need = (path: keyof typeof operationAccess) =>
    t("payroll.exports.needAccess", { requirement: requirementText(operationAccess[path]) }).replaceAll("&", "&amp;");
  const ledgerNeed = need("GET /api/v1/payroll/runs/{id}/wage-ledger");
  const bankNeed = need("GET /api/v1/payroll/runs/{id}/bank-transfer-export");
  expect(ledgerNeed).toContain(t("accessCodes.level.export"));

  const viewOnly = renderExports(["view"]);
  expect(viewOnly).toContain(ledgerNeed);
  expect(viewOnly).toContain(bankNeed);

  const exportOnly = renderExports(["view", "export"]);
  expect(exportOnly).not.toContain(ledgerNeed);
  expect(exportOnly).toContain(bankNeed);

  // The masked preview needs the pay grants; the payout file carries account numbers and needs the bank export too.
  const bankPath = operationAccess["GET /api/v1/payroll/runs/{id}/bank-transfer-export"];
  const bankFileNeed = t("payroll.exports.needAccess", {
    requirement: requirementText({ allOf: [...bankPath.allOf, { domain: "bank", level: "export", tenant: true, scopes: ["TENANT"] }] }),
  }).replaceAll("&", "&amp;");
  const payOnly = renderExports(["view", "edit", "export"]);
  expect(payOnly).not.toContain(ledgerNeed);
  expect(payOnly).not.toContain(bankNeed);
  expect(payOnly).toContain(bankFileNeed);
  expect(bankFileNeed).toContain(t("accessCodes.domain.bank"));

  const full = renderExports(["view", "edit", "export"], true);
  expect(full).not.toContain(ledgerNeed);
  expect(full).not.toContain(bankNeed);
  expect(full).not.toContain(bankFileNeed);
  // The bank file comes as an xlsx beside the CSV, as the register does.
  expect(full.split(t("payroll.exports.downloadXlsx")).length - 1).toBe(2);
  // Access still loading leaves the server downloads open; only the browser-built register file waits, and it says
  // it is checking rather than flashing a refusal at an account that may hold the grant.
  const unknown = renderExports(null);
  expect(unknown).not.toContain(ledgerNeed);
  expect(unknown).not.toContain(bankNeed);
  expect(unknown).toContain(t("payroll.exports.checkingAccess"));
});

test("once the run's bank file went to the bank, the bank tab offers marked copies, not another file", () => {
  reads.set("/api/v1/access/me", { is_ops: false, entries: [grant("view"), grant("edit"), grant("export"), grant("export", "bank")] });
  const submitted = (status: "SUBMITTED_TO_BANK" | "PAID") => wrap(<RunExportsSheet detail={recorded(status)}
    entityLabel="Entity A" visibleLines={[]} onClose={() => {}} />);
  for (const status of ["SUBMITTED_TO_BANK", "PAID"] as const) {
    const html = submitted(status);
    expect(html).toContain(t("payroll.exports.bank.copyCsv"));
    expect(html).toContain(t("payroll.exports.bank.copyXlsx"));
    // Only the wage ledger still offers its own files.
    expect(html.split(t("payroll.exports.downloadXlsx")).length - 1).toBe(1);
  }
  reads.clear();
});

test.each([
  ["SCHEDULED", ["SUBMITTED_TO_BANK"]],
  ["SUBMITTED_TO_BANK", ["PAID", "FAILED"]],
  ["FAILED", ["SCHEDULED"]],
] as const)("after %s the payment sheet starts with the step that is possible and offers no other", (status, offered) => {
  const unpaid = { line_id: "l1", employee_name: "Ann Example", reason: "NO_ACCOUNT", net_pay_won: 1_000 };
  const detail = { ...recorded(status), bank_transfer: { outstanding_won: 1_000, unpaid: [unpaid] } } as unknown as PayrollRunDetail;
  const html = wrap(<RunLifecycleSheet kind="attestDisbursement" detail={detail} runHeadcount={1} bankHoldCount={1} onClose={() => {}} />);
  const radios = [...html.matchAll(/<label[^>]*data-rac[^>]*>.*?<\/label>/g)].map(([label]) => label);
  expect(radios.map((radio) => radio.replace(/<[^>]+>/g, ""))).toEqual(offered.map((state) => t(`payrollRun.disbursement.status.${state}`)));
  expect(radios.map((radio) => radio.includes("data-selected"))).toEqual(offered.map((_, i) => i === 0));
  // Whom the bank file left out is read from the file that went to the bank, so before anybody says it is paid.
  expect(html.includes("Ann Example")).toBe(status === "SUBMITTED_TO_BANK");
  expect(html).toContain(`>${commitLabel({ kind: "payment", mode: "record" })}<`);
  expect(html.includes(t("payrollRun.disbursement.copyOnly"))).toBe(status === "SCHEDULED");
});

test("the register file built in the browser waits for the export grant on both export sheets", () => {
  const label = t("payroll.run.exportDownload");
  const need = t("payroll.exports.needAccess", { requirement: requirementText(operationAccess["GET /api/v1/payroll/runs/{id}/wage-ledger"]) }).replaceAll("&", "&amp;");
  // The exports sheet keeps the button with its reason beside it; the older sheet names the grant in its foot
  // and offers no download.
  const blocked = (html: string) => new RegExp(`aria-disabled="true"[^>]*>${label}</button><span[^>]*><span id="[^"]+">${need}</span>`).test(html);
  const footBlocked = (html: string) => html.includes(need) && !html.includes(`>${label}</button>`);
  const offered = (html: string) => new RegExp(`<button(?![^>]*aria-disabled)[^>]*>${label}</button>`).test(html);
  const sheets = (levels: ("view" | "export")[] | null) => {
    if (levels) reads.set("/api/v1/access/me", { is_ops: false, entries: levels.map((l) => grant(l)) });
    const approved = { ...sampleDetail, run: { ...sampleDetail.run, status: "APPROVED" as const } };
    const html = [
      wrap(<RunExportsSheet detail={approved} entityLabel="Entity A" visibleLines={[]} onClose={() => {}} />),
      wrap(<RunActionSheets detail={approved} entityLabel="Entity A" visibleLines={[]} exportOpen onCloseExport={() => {}} />),
    ];
    reads.clear();
    return html;
  };
  // No server check stands behind a file the browser builds: it waits while access loads, then names the grant.
  for (const [exportsSheet, olderSheet] of [sheets(["view"])]) {
    expect(blocked(exportsSheet!)).toBe(true);
    expect(footBlocked(olderSheet!)).toBe(true);
  }
  const checking = t("payroll.exports.checkingAccess");
  for (const html of sheets(null)) {
    expect(html).toContain(checking);
    expect(html).not.toContain(need);
    expect(offered(html)).toBe(false);
  }
  for (const html of sheets(["view", "export"])) expect(offered(html)).toBe(true);
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { beforeAll, beforeEach, expect, test, vi } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { fmtMonth } from "@console/i18n/format";
import type { PayrollLineSummary, PayrollRunDetail } from "../domain/run-register";
import { resolveRenderState } from "../../../lib/state-slot-harness";
import { RunConsole } from "./run-console";

type RunQuerySnapshot = {
  id: string;
  query?: { limit?: number; offset?: number; missing_bank_only?: boolean; attention_only?: boolean; q?: string; legal_entity_id?: string; workplace_id?: string };
};

const h = vi.hoisted(() => ({
  rendering: false, stateIdx: 0, states: [] as unknown[], effects: [] as (() => void)[], navigate: vi.fn(),
  runQueries: [] as RunQuerySnapshot[], detailByKey: new Map<string, PayrollRunDetail>(),
  periodChange: undefined as ((v: string | undefined) => void) | undefined,
  groupChange: undefined as ((v: string | undefined) => void) | undefined,
  filterChange: undefined as ((v: "all" | "attention") => void) | undefined,
  filtersReleased: true,
  workplaceChange: undefined as ((v: string | undefined) => void) | undefined,
  workplaceNames: [] as string[], structure: undefined as unknown,
  nextPageClick: undefined as (() => void) | undefined, prevPageClick: undefined as (() => void) | undefined,
  primaryAction: undefined as (() => void) | undefined, exportAction: undefined as (() => void) | undefined,
  defaultDetail: undefined as PayrollRunDetail | undefined,
  scopeLookup: { isPending: false, isFetching: false, data: null as PayrollRunDetail["run"] | null | undefined },
}));

vi.mock("../../../lib/release-toggles", () => ({
  useReleaseToggle: (name: string) => name === "payroll-register-filters" && h.filtersReleased,
}));

vi.mock("@tanstack/react-router", () => ({
  useNavigate: () => h.navigate,
  Link: ({ children, className }: { children: ReactNode; className?: string }) => <bdi className={className}>{children}</bdi>,
}));

vi.mock("react", async original => {
  const react = await original<typeof import("react")>();
  return {
    ...react,
    useState: <T,>(initial: T | (() => T)) => resolveRenderState(h, initial, react.useState),
    useEffect: (fn: () => void | (() => void)) => {
      if (h.rendering) h.effects.push(() => { fn(); });
    },
  };
});

vi.mock("@tanstack/react-query", async original => {
  const actual = await original<typeof import("@tanstack/react-query")>();
  return {
    ...actual,
    useQuery: (descriptor: Record<string, unknown>) => {
      const tuple = Object.values(descriptor).find(Array.isArray) as [string, Record<string, unknown> | null] | undefined;
      const keyText = JSON.stringify(tuple ?? descriptor);
      if (keyText.includes("/api/v1/payroll/pay-groups")) {
        return {
          isPending: false, isFetching: false, isSuccess: true, isError: false, error: null, isPlaceholderData: false, refetch: () => {},
          data: {
            manageable_group_ids: ["g-1", "g-2"],
            legal_entities: [{ id: "ent-1", name: "Alpha Corp" }, ...(h.structure ? [{ id: "ent-2", name: "Beta Corp" }] : [])],
            items: [
              { id: "g-1", legal_entity_id: "ent-1", name: "Monthly Staff" },
              { id: "g-2", legal_entity_id: "ent-1", name: "Executive" },
            ],
          },
        };
      }
      if (keyText.includes("/api/v1/org-structure")) {
        return { isPending: false, isFetching: false, isSuccess: true, isError: false, error: null, isPlaceholderData: false, refetch: () => {}, data: h.structure };
      }
      if (keyText.includes('"lookup":"scope"')) {
        const enabled = descriptor.enabled !== false;
        return {
          isPending: enabled ? h.scopeLookup.isPending : true,
          isFetching: enabled ? h.scopeLookup.isFetching : false,
          isSuccess: enabled && !h.scopeLookup.isPending && !h.scopeLookup.isFetching,
          isError: false, error: null, isPlaceholderData: false, refetch: () => {},
          data: enabled ? h.scopeLookup.data : undefined,
        };
      }
      if (keyText.includes("/api/v1/payroll/runs/{id}")) {
        const params = (tuple?.[1] ?? {}) as { path?: { id?: string }; query?: RunQuerySnapshot["query"] };
        const runId = params.path?.id ?? "";
        const q = params.query;
        h.runQueries.push({ id: runId, query: q });
        const lookupKey = `${runId}:${q?.offset ?? 0}:${q?.attention_only ? "att" : "all"}`;
        const data = h.detailByKey.get(lookupKey) ?? h.detailByKey.get(runId) ?? h.defaultDetail;
        return { isPending: false, isFetching: false, isSuccess: Boolean(data), isError: false, error: null, isPlaceholderData: false, refetch: () => {}, data };
      }
      return { isPending: false, isFetching: false, isSuccess: true, isError: false, error: null, isPlaceholderData: false, refetch: () => {}, data: undefined };
    },
  };
});

vi.mock("./run-console-toolbar", () => ({
  RunConsoleFilters: (p: {
    activePeriod: string; setPeriodOverride: (v: string | undefined) => void; setGroupOverride: (v: string | undefined) => void;
    handleFilterChange: (v: "all" | "attention") => void; scopeMismatch?: boolean; runHeadcount: number; attentionCount: number;
    lineFilters?: { setWorkplace: (v: string | undefined) => void; workplaces: { name: string }[] };
  }) => {
    h.workplaceNames = p.lineFilters?.workplaces.map(wp => wp.name) ?? [];
    h.workplaceChange = p.lineFilters?.setWorkplace;
    h.periodChange = p.setPeriodOverride;
    h.groupChange = p.setGroupOverride;
    h.filterChange = p.handleFilterChange;
    return <div data-period={p.activePeriod} data-mismatch={String(Boolean(p.scopeMismatch))} data-headcount={String(p.runHeadcount)} data-attention={String(p.attentionCount)} />;
  },
  RunConsoleTools: (p: { onOpenExport: () => void }) => { h.exportAction = p.onOpenExport; return <div data-testid="tools">{t("payroll.run.export")}</div>; },
}));

vi.mock("./run-console-sheets", () => ({
  RunPrecheckBlockers: (p: { attentionCount: number }) => <div data-testid="precheck">{String(p.attentionCount)}</div>,
  RunActionSheets: (p: { detail?: PayrollRunDetail; exportOpen: boolean; retroOpen?: boolean }) =>
    p.exportOpen && p.detail ? <div data-testid="export-sheet">{p.detail.run.id}</div> : null,
}));

vi.mock("../../../ui/patterns/register-totals", () => ({
  RegisterTotals: (props: {
    head: { meta?: ReactNode; filters?: ReactNode; tools?: ReactNode; primary?: { label: string; onAction: () => void } };
    totals?: ReactNode;
    blockers?: ReactNode;
    register?: ReactNode;
    foot?: ReactNode;
    statusSegments?: { id: string; content: string }[] | null;
    overlays?: ReactNode;
  }) => {
    h.primaryAction = props.head.primary?.onAction;
    return (
      <div>
        <header>{props.head.meta}{props.head.filters}{props.head.tools}{props.head.primary && <bdi data-testid="primary">{props.head.primary.label}</bdi>}</header>
        <section data-testid="totals">{props.totals}</section>
        <section data-testid="blockers">{props.blockers}</section>
        <main>{props.register}</main>
        <footer data-testid="foot">{props.foot}</footer>
        <aside data-testid="status">{props.statusSegments?.map(s => <bdi key={s.id}>{s.content}</bdi>)}</aside>
        <div data-testid="overlays">{props.overlays}</div>
      </div>
    );
  },
}));

vi.mock("../../../ui/button/button", () => ({
  Button: ({ children, onClick }: { children: ReactNode; onClick?: () => void }) => {
    const label = renderToStaticMarkup(<>{children}</>);
    if (onClick && label.includes("Next")) h.nextPageClick = onClick;
    if (onClick && label.includes("Previous")) h.prevPageClick = onClick;
    return <bdi data-btn="true">{children}</bdi>;
  },
  Check: () => null,
}));

function makeLine(id: string, name: string, blocked = false): PayrollLineSummary {
  return {
    id, employee_id: `emp-${id}`, employee_number: `E-${id}`, employee_display_name: name, employee_company: "Alpha Corp",
    work_days: 22, overtime_hours: 0, leave_used: 0, gross_pay_source_present: !blocked, net_pay_source_present: !blocked,
    bank_account_registered: true, nts_tax_row_status: blocked ? "REQUIRED_NOT_SUPPLIED" : "VERIFIED_SOURCE_ROW",
    calculation_status: blocked ? "BLOCKED_LEGAL_GATE" : "READY_FOR_REVIEW",
    blockers: blocked ? ["SOURCE_AMOUNTS_INVALID"] : [],
    gross_won: blocked ? null : 3_000_000, total_deductions_won: blocked ? null : 300_000, net_won: blocked ? null : 2_700_000,
  };
}

function makeDetail(opts: {
  id: string; month: string; gross: number; net: number; lines: PayrollLineSummary[];
  linesTotal?: number; linesLimit?: number; linesOffset?: number; blockedLines?: number; status?: PayrollRunDetail["run"]["status"];
}): PayrollRunDetail {
  return {
    run: {
      id: opts.id, legal_entity_id: "ent-1", pay_group_id: "g-1", kind: "REGULAR", attribution_month: opts.month,
      pay_date: `${opts.month}-25`, period_start: `${opts.month}-01`, period_end: `${opts.month}-28`,
      variable_period_start: `${opts.month}-01`, variable_period_end: `${opts.month}-15`,
      source_label: opts.month, status: opts.status ?? "CALCULATED", calculation_enabled: true,
      created_at: "2026-10-01T00:00:00Z", updated_at: "2026-10-01T00:00:00Z",
    },
    legal_basis: {}, source_summary: {}, lines: opts.lines,
    lines_total: opts.linesTotal ?? opts.lines.length, lines_limit: opts.linesLimit ?? 50, lines_offset: opts.linesOffset ?? 0,
    exceptions_open: 0, exceptions_total: 0, missing_bank_account_count: 0,
    calculation: {
      version: 1, calculated_at: "2026-10-20T00:00:00Z",
      calculated_lines: (opts.linesTotal ?? opts.lines.length) - (opts.blockedLines ?? 0),
      blocked_lines: opts.blockedLines ?? 0, payable: true, kernel_rate_table: "2026-KR",
      total_gross_won: opts.gross, total_deductions_won: opts.gross - opts.net, total_net_won: opts.net,
    },
    disbursement: null, payslip_delivery: null,
  };
}

function renderRun(id: string, scope?: { workplaceId?: string }) {
  h.stateIdx = 0; h.effects = []; h.primaryAction = undefined; h.exportAction = undefined;
  h.nextPageClick = undefined; h.prevPageClick = undefined; h.rendering = true;
  let html = "";
  try { html = renderToStaticMarkup(<RunConsole id={id} scope={scope} />); } finally { h.rendering = false; }
  for (const fn of h.effects) fn();
  return html;
}

beforeAll(() => loadCatalog("en"));
beforeEach(() => {
  h.states = []; h.effects = []; h.runQueries = []; h.detailByKey.clear(); h.structure = undefined;
  h.defaultDetail = undefined; h.navigate.mockReset(); h.filtersReleased = true;
  h.scopeLookup = { isPending: false, isFetching: false, data: null };
});

test("period/group switch hides previous run totals and blocks exports/lifecycle actions while resolving or missing, then activates B", () => {
  const runA = makeDetail({ id: "run-a", month: "2026-10", gross: 3_567_000, net: 3_141_755, lines: [makeLine("l-a", "Alice")] });
  const runB = makeDetail({ id: "run-b", month: "2026-11", gross: 5_200_000, net: 4_650_000, lines: [makeLine("l-b", "Bob")], status: "APPROVED" });
  h.detailByKey.set("run-a", runA);
  h.detailByKey.set("run-b", runB);

  const htmlA = renderRun("run-a");
  expect(htmlA).toContain("3,567,000");
  expect(htmlA).toContain(t("payroll.run.requestApproval"));
  expect(htmlA).toContain(t("payroll.run.export"));
  const stalePrimaryA = h.primaryAction!;
  const staleExportA = h.exportAction!;
  staleExportA();
  expect(renderRun("run-a")).toContain('data-testid="export-sheet">run-a<');

  // Switch to Period B while lookup is delayed (resolving): A's totals, open export sheet, and actions vanish.
  h.scopeLookup = { isPending: true, isFetching: true, data: undefined };
  h.periodChange!("2026-11");
  staleExportA();
  stalePrimaryA();
  const resolvingHtml = renderRun("run-a");
  expect(resolvingHtml).toContain(`aria-label="${t("common.loading")}"`);
  expect(resolvingHtml).not.toContain("3,567,000");
  expect(resolvingHtml).not.toContain("3,141,755");
  expect(resolvingHtml).not.toContain("export-sheet");
  expect(resolvingHtml).not.toContain(t("payroll.run.requestApproval"));
  expect(resolvingHtml).not.toContain(t("payroll.run.export"));
  expect(h.primaryAction).toBeUndefined();
  expect(h.exportAction).toBeUndefined();

  // Period B lookup finishes with NO run (missing): empty state shown, A's totals/actions still blocked.
  h.scopeLookup = { isPending: false, isFetching: false, data: null };
  const missingHtml = renderRun("run-a");
  expect(missingHtml).toContain(t("payroll.run.emptyPeriod", { month: fmtMonth("2026-11") }));
  expect(missingHtml).not.toContain("3,567,000");
  expect(missingHtml).not.toContain("export-sheet");
  expect(missingHtml).not.toContain(t("payroll.run.requestApproval"));
  expect(missingHtml).not.toContain(t("payroll.run.export"));
  expect(h.primaryAction).toBeUndefined();

  // Switching pay group to one with no run also hides previous group's totals and blocks actions.
  h.periodChange!(undefined);
  h.groupChange!("ent-1:g-2");
  const missingGroupHtml = renderRun("run-a");
  expect(missingGroupHtml).toContain('data-mismatch="true"');
  expect(missingGroupHtml).not.toContain("3,567,000");
  expect(missingGroupHtml).not.toContain(t("payroll.run.requestApproval"));
  expect(h.primaryAction).toBeUndefined();

  // Period B resolves -> onSelectRun navigates to run-b -> run-b totals and actions activate cleanly.
  h.groupChange!(undefined);
  h.periodChange!("2026-11");
  h.scopeLookup = { isPending: false, isFetching: false, data: runB.run };
  renderRun("run-a");
  expect(h.navigate).toHaveBeenCalledWith({ to: "/payroll/runs/$id", params: { id: "run-b" }, search: { workplace: undefined } });
  const htmlB = renderRun("run-b");
  expect(htmlB).toContain("5,200,000");
  expect(htmlB).toContain("4,650,000");
  expect(htmlB).toContain(t("payrollRun.cta.scheduleDisbursement"));
  expect(htmlB).not.toContain("3,567,000");
  expect(h.primaryAction).toBeDefined();
});

test("attention filter reaches the only blocked employee on page 2 via server attention_only and keeps pagination active when page 1 is empty", () => {
  const page1Clean = Array.from({ length: 50 }, (_, i) => makeLine(`c-${i}`, `Clean ${i}`));
  const blockedEmp = makeLine("b-51", "Blocked Employee Page 2", true);
  h.detailByKey.set("run-p:0:all", makeDetail({ id: "run-p", month: "2026-10", gross: 150_000_000, net: 135_000_000, lines: page1Clean, linesTotal: 51, linesLimit: 50, linesOffset: 0, blockedLines: 1 }));
  h.detailByKey.set("run-p:0:att", makeDetail({ id: "run-p", month: "2026-10", gross: 150_000_000, net: 135_000_000, lines: [blockedEmp], linesTotal: 1, linesLimit: 50, linesOffset: 0, blockedLines: 1 }));

  const initialHtml = renderRun("run-p");
  expect(initialHtml).toContain('data-attention="1"');
  h.filterChange!("attention");
  const serverFilteredHtml = renderRun("run-p");
  expect(h.runQueries.some(q => q.id === "run-p" && q.query?.attention_only === true)).toBe(true);
  expect(serverFilteredHtml).toContain("Blocked Employee Page 2");

  // Also verify pagination fallback when page 1 has 0 matching rows while page 2 exists.
  h.states = [];
  h.detailByKey.set("run-p:0:att", makeDetail({ id: "run-p", month: "2026-10", gross: 150_000_000, net: 135_000_000, lines: page1Clean, linesTotal: 51, linesLimit: 50, linesOffset: 0, blockedLines: 1 }));
  h.detailByKey.set("run-p:50:att", makeDetail({ id: "run-p", month: "2026-10", gross: 150_000_000, net: 135_000_000, lines: [blockedEmp], linesTotal: 51, linesLimit: 50, linesOffset: 50, blockedLines: 1 }));
  renderRun("run-p");
  h.filterChange!("attention");
  const emptyPage1Html = renderRun("run-p");
  expect(emptyPage1Html).toContain(t("payroll.run.noMatch"));
  expect(emptyPage1Html).toContain("1–50 of 51");
  expect(h.nextPageClick).toBeDefined();
  h.nextPageClick!();
  const page2Html = renderRun("run-p");
  expect(page2Html).toContain("Blocked Employee Page 2");
  expect(h.prevPageClick).toBeDefined();
});

test("the register asks the server for the URL's workplace, and a workplace choice goes into the URL", () => {
  h.detailByKey.set("run-w", makeDetail({ id: "run-w", month: "2026-10", gross: 1, net: 1, lines: [makeLine("l-w", "Alice")] }));
  renderRun("run-w", { workplaceId: "wp-1" });
  expect(h.runQueries.some(read => read.id === "run-w" && read.query?.workplace_id === "wp-1")).toBe(true);
  expect(h.runQueries.some(read => read.query && "legal_entity_id" in read.query)).toBe(false);
  h.workplaceChange!("wp-2");
  expect(h.navigate).toHaveBeenCalledWith(expect.objectContaining({ to: "/payroll/runs/$id", params: { id: "run-w" }, search: { workplace: "wp-2" } }));
});

test("a run's register offers only its own legal entity's workplaces", () => {
  const site = (id: string, name: string) => ({ id, kind: "WORKPLACE", name });
  h.structure = { entities: [{ id: "ent-1", name: "Alpha Corp", children: [site("wp-a", "Head Office")] }, { id: "ent-2", name: "Beta Corp", children: [site("wp-b", "Head Office")] }] };
  h.detailByKey.set("run-n", makeDetail({ id: "run-n", month: "2026-10", gross: 1, net: 1, lines: [makeLine("l-n", "Alice")] }));
  renderRun("run-n");
  expect(h.workplaceNames).toEqual(["Head Office"]);
});

test("narrowed to a workplace, the run's counts and totals are labelled as the whole run's", () => {
  h.detailByKey.set("run-x", makeDetail({ id: "run-x", month: "2026-10", gross: 9_000_000, net: 8_000_000, lines: [makeLine("l-x", "Alice")], linesTotal: 1 }));
  const narrowed = renderRun("run-x", { workplaceId: "wp-1" });
  expect(narrowed).toContain(t("payroll.run.wholeRun"));
  expect(narrowed).toContain(t("payroll.run.statusTargetWholeRun", { count: 1 }));
  h.states = [];
  const whole = renderRun("run-x");
  expect(whole).not.toContain(t("payroll.run.wholeRun"));
});

test("without the register filters released the URL's workplace narrows nothing", () => {
  h.filtersReleased = false;
  h.detailByKey.set("run-o", makeDetail({ id: "run-o", month: "2026-10", gross: 1, net: 1, lines: [makeLine("l-o", "Alice")] }));
  renderRun("run-o", { workplaceId: "wp-1" });
  expect(h.runQueries.every(read => !read.query?.workplace_id)).toBe(true);
  expect(h.workplaceChange).toBeUndefined();
});

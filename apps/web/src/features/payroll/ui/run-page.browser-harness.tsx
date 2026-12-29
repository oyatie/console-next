// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll } from "vitest";
import type { Page } from "@playwright/test";
import { loadCatalog } from "@console/i18n";
import { startHarness } from "../../../lib/browser-test";
import type { PayrollRun } from "../api";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { app } from '/apps/web/src/routes/app.ts';
import { payrollRoutes } from '/apps/web/src/routes/payroll.ts';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const root = createRootRoute();
app.update({ getParentRoute: () => root, beforeLoad: undefined });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([...payrollRoutes])]),
  history: createMemoryHistory({ initialEntries: [new URLSearchParams(location.search).get('at')] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
window.readAgain = () => client.invalidateQueries();
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;

export const id = (n: number) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
export const [RUN, WORKPLACE] = [id(1), id(4)] as const;
const [ENTITY, GROUP] = [id(2), id(3)] as const;
export const at = "2026-12-01T00:00:00Z";

const figures = (people: number, net: number) => ({ calculated_lines: people, blocked_lines: 0,
  total_gross_won: net + 1000, total_deductions_won: 1000, total_net_won: net });
/** The reads a run's page makes; `run` answers the run's own, and a test's later route goes first. */
export const serveRun = (page: Page, run: (search: URLSearchParams) => object) => page.route("**/api/v1/**", route => {
  const { pathname, searchParams } = new URL(route.request().url());
  const json = (body: unknown) => route.fulfill({ json: body });
  if (pathname === "/api/v1/release-toggles") return json({ enabled: ["payroll-register-filters"] });
  if (pathname === "/api/v1/access/me") return json({ is_ops: false, entries: ["view", "edit"].map(level => ({
    grant_id: level, domain: "pay", level, enforcement: "ENFORCED", scope: { kind: "TENANT" } })) });
  if (pathname === "/api/v1/payroll/pay-groups") return json({ legal_entities: [{ id: ENTITY, name: "Entity" }],
    items: [{ id: GROUP, legal_entity_id: ENTITY, name: "Group" }] });
  if (pathname === "/api/v1/org-structure") return json({ entities: [{ id: ENTITY, name: "Entity", kind: "LEGAL_ENTITY",
    headcount: 120, children: [{ id: WORKPLACE, name: "Plant", kind: "WORKPLACE", headcount: 1, children: [] }] }] });
  if (pathname !== "/api/v1/payroll/runs/" + RUN) return route.fulfill({ status: 404, json: { error: { code: "not_found", message: "" } } });
  return json(run(searchParams));
});
export const runDetail = (status: PayrollRun["status"], net: number, filtered = false) => ({
  run: { id: RUN, legal_entity_id: ENTITY, pay_group_id: GROUP, kind: "REGULAR", attribution_month: "2026-12", pay_date: "2027-01-10",
    period_start: "2026-12-01", period_end: "2026-12-31", source_label: "Run", status, calculation_enabled: true, created_at: at, updated_at: at },
  decision_version: `run-at-${net}`,
  legal_basis: {}, source_summary: {}, lines_total: filtered ? 1 : 120, lines_limit: 50, lines_offset: 0,
  lines: [{ id: id(9), employee_id: id(10), employee_display_name: filtered ? "Filtered Person" : "Someone", employee_company: "Entity",
    bank_account_registered: true, calculation_status: "READY_FOR_REVIEW", blockers: [], net_won: 7_000 }],
  missing_bank_account_count: 0, exceptions_open: 0, exceptions_total: 0, disbursement: null, payslip_delivery: null,
  calculation: { version: 1, calculated_at: at, payable: true, kernel_rate_table: "table", ...figures(120, net) },
  lines_calculation: filtered ? figures(1, 7_000) : figures(120, net),
});

/** Serves the payroll routes to a browser for the tests of one file. `name` is the file's own. */
export function serveRuns(name: string) {
  let h: Awaited<ReturnType<typeof startHarness>>;
  beforeAll(async () => { await loadCatalog("ko"); h = await startHarness(name, code); }, 60_000);
  afterAll(async () => { await h?.close(); });
  return () => h;
}

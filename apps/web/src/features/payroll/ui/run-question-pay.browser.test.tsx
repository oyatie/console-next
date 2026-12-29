// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import { startHarness } from "../../../lib/browser-test";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { i18n, loadCatalog } from '@console/i18n';
import { RunConsole } from '/apps/web/src/features/payroll/ui/run-console.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
i18n.set('ko');
await loadCatalog();
const root = createRootRoute();
const run = createRoute({ getParentRoute: () => root, path: '/payroll/runs/$id', component: () => e(RunConsole, { id: 'run' }) });
const router = createRouter({ routeTree: root.addChildren([run]), history: createMemoryHistory({ initialEntries: ['/payroll/runs/run'] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;
const people = Array.from({ length: 60 }, (_, n) => `Person ${String(n + 1).padStart(2, "0")}`);
const line = (name: string) => ({ id: `line-${name}`, employee_id: name, employee_display_name: name, employee_company: "Entity A", calculation_status: "READY_FOR_REVIEW",
  bank_account_registered: true, blockers: [], notices: [], deductions: [], provisional_rate_codes: [], work_days: 20, overtime_minutes: 60, leave_used: 0, time_source: "CLOSED_ATTENDANCE",
  base_pay_won: 2_700_000, overtime_pay_won: 0, meal_allowance_won: 0, gross_won: 2_700_000, total_deductions_won: 0, net_won: 2_700_000 });
const question = (name: string) => ({ id: name, run_id: "run", line_id: `line-${name}`, employee_id: name, employee_display_name: name, kind: "OVERTIME_ALLOWANCE",
  severity: "warn", amount_delta_won: null, summary_ko: "", linked_refs: [], detail: { overtime_hours: 1 }, status: "OPEN", resolved_reason: null, carried_from_run_id: null, created_at: "2026-11-01T00:00:00Z" });

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => { await loadCatalog("ko"); i18n.set("ko"); h = await startHarness("run-question-pay", code); }, 60_000);
afterAll(async () => { await h?.close(); });

test("a question about overtime shows its pay for a person on another page of the register too", async () => {
  const { page } = h;
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.route(url => url.pathname.startsWith("/api/"), route => {
    const url = new URL(route.request().url());
    const read = url.pathname.replace("/api/v1/", "");
    if (read === "payroll/runs/run/exceptions") {
      const items = [people[0]!, people[57]!].map(question);
      return route.fulfill({ json: { decision_version: "v", items, total: 2, open: 2, limit: 50, offset: 0 } });
    }
    if (read === "payroll/pay-groups") return route.fulfill({ json: { legal_entities: [{ id: "a", name: "Entity A" }], items: [{ id: "g", legal_entity_id: "a", name: "Group" }] } });
    if (read !== "payroll/runs/run") return route.abort();
    const q = url.searchParams.get("q") ?? "";
    const offset = Number(url.searchParams.get("offset") ?? 0);
    const found = people.filter(name => name.includes(q));
    return route.fulfill({ json: {
      run: { id: "run", legal_entity_id: "a", pay_group_id: "g", kind: "REGULAR", attribution_month: "2026-10", pay_date: "2026-11-10", period_start: "2026-10-01", period_end: "2026-10-31",
        status: "CALCULATED", calculation_enabled: true, created_at: "2026-11-01T00:00:00Z", updated_at: "2026-11-01T00:00:00Z" },
      legal_basis: {}, source_summary: {}, lines: found.slice(offset, offset + 50).map(line), lines_total: found.length, lines_limit: 50, lines_offset: offset,
      exceptions_open: 2, exceptions_total: 2, missing_bank_account_count: 0, disbursement: null, payslip_delivery: null,
      calculation: { version: 1, calculated_at: "2026-11-01T00:00:00Z", calculated_lines: 60, blocked_lines: 0, payable: false, kernel_rate_table: "2026-KR",
        total_gross_won: 60 * 2_700_000, total_deductions_won: 0, total_net_won: 60 * 2_700_000 },
    } });
  });
  await page.goto(h.url);
  await page.getByRole("button", { name: t("payrollRun.tool.exceptions") }).first().click();
  const nothing = page.getByText(t("payrollRun.exceptions.overtimePaid", { won: t("payroll.employee.won", { amount: "0" }) }), { exact: true });
  await expect(nothing).toHaveCount(1);
  await page.getByRole("button", { name: t("payrollRun.exceptions.showOvertimePaid"), exact: true }).press("Enter");
  // The register shows their line, and the question what it pays; the other person's question now has the way.
  await expect(page.getByRole("row", { name: people[57]! })).toBeVisible();
  await expect(page.getByRole("row", { name: people[0]! })).toHaveCount(0);
  await expect(nothing).toHaveCount(1);
  await expect(nothing).toBeFocused();
  await expect(page.getByRole("button", { name: t("payrollRun.exceptions.showOvertimePaid"), exact: true })).toHaveCount(1);
});

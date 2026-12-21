// SPDX-License-Identifier: LicenseRef-Proprietary
import { test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate } from "@console/i18n/format";
import { startHarness } from "../lib/browser-test";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { app } from '/apps/web/src/routes/app.ts';
import { attendanceRoutes } from '/apps/web/src/routes/attendance.ts';
import { payrollRoutes } from '/apps/web/src/routes/payroll.ts';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const root = createRootRoute();
app.update({ getParentRoute: () => root, beforeLoad: undefined });
const entry = location.search.includes('pay') ? '/payroll' : '/attendance?month=2026-12&tab=schedule';
const router = createRouter({ routeTree: root.addChildren([app.addChildren([...attendanceRoutes, ...payrollRoutes])]),
  history: createMemoryHistory({ initialEntries: [entry] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;

test("department views only request visible dates, runs and register lines", async () => {
  await loadCatalog("ko");
  const h = await startHarness("department-records", code);
  const { page } = h;
  try {
    const seen = new Set<string>();
    const run = { id: "00000000-0000-4000-8600-000000000011", kind: "REGULAR", period_start: "2026-12-01",
      period_end: "2026-12-31", pay_date: "2027-01-10", status: "READY_FOR_REVIEW" };
    const minutes = { recognised: 455, unrecognised: 5, not_worked: 0 };
    const runs = "/api/v1/payroll/runs";
    const month = "/api/v1/attendance/month";
    await page.route("**/api/v1/**", route => {
      const { pathname, searchParams } = new URL(route.request().url());
      if (pathname === "/api/v1/release-toggles") return route.fulfill({ json: { items: [] } });
      seen.add(route.request().method() + " " + pathname);
      if (pathname === "/api/v1/access/me") return route.fulfill({ json: { is_ops: false,
        entries: ["hr_basic", "pay"].map(domain => ({
          grant_id: domain, domain, level: "view", enforcement: "ENFORCED", scope: { kind: "DEPARTMENT" },
        })) } });
      if (pathname === month) return route.fulfill({ json: {
        month: searchParams.get("month"), people_total: 1, next_cursor: null, rows: [{
          employee_id: "employee", employee_number: "D011", name: "Kim", totals: minutes,
          cells: [{ date: "2026-12-19", ...minutes }],
        }],
      } });
      if (pathname === runs) return route.fulfill({ json: { items: [run], offset: 0, limit: 50, total: 1 } });
      if (pathname === runs + "/" + run.id) return route.fulfill({ json: {
        run, lines_total: 1, lines_limit: 50, lines_offset: 0, scope_limited: true,
        lines: [{ id: "line", employee_display_name: "Kim", employee_number: "D011", gross_won: 432100, net_won: null }],
        calculation: { total_gross_won: 432100, total_net_won: null },
      } });
      return route.fulfill({ status: 403, json: {} });
    });
    const checkLayout = async (visible: ReturnType<typeof page.getByText>) => {
      for (const width of [1440, 1280, 390]) for (const theme of ["light", "dark"]) {
        await page.setViewportSize({ width, height: 844 });
        await page.evaluate(value => { document.documentElement.dataset.theme = value; }, theme);
        await expect(visible).toBeVisible();
        await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
      }
    };
    await page.setViewportSize({ width: 390, height: 844 });
    await page.goto(h.url);
    const person = page.getByRole("button", { name: "Kim" });
    await expect(person).toBeVisible({ timeout: 15000 });
    await person.click();
    await expect(page.getByText(fmtDate("2026-12-19"))).toBeVisible();
    await expect(page.getByText(fmtDate("2026-12-01"))).toHaveCount(0);
    await expect(page.getByText("7:35", { exact: true })).toBeVisible();
    await page.getByRole("button", { name: new RegExp(t("attendanceRecords.back")) }).click();
    await expect(person).toBeVisible();
    await checkLayout(person);
    await page.goto(h.url + "?pay");
    const link = page.getByRole("link", { name: /2026/ });
    await expect(link).toBeVisible({ timeout: 15000 });
    await checkLayout(link);
    await link.click();
    await expect(page.getByText(/Kim D011/)).toBeVisible({ timeout: 15000 });
    await expect(page.getByText(t("payroll.scope.register"))).toBeVisible();
    await expect(page.getByText(/432,100/).first()).toBeVisible();
    await expect(page.getByText(t("payroll.employee.notComputed")).first()).toBeVisible();
    await checkLayout(page.getByText(/Kim D011/));
    expect(seen).toEqual(new Set(["GET /api/v1/access/me", "GET " + month, "GET " + runs, "GET " + runs + "/" + run.id]));
  } finally {
    await h.close();
  }
}, 60_000);

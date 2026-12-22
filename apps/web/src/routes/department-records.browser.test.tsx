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
const { search } = location;
const entry = search.includes('pay') ? '/payroll' : '/attendance?month=2026-12&tab=schedule' + search.replace('?', '&');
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
    let calculated = true;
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
        run, lines_total: 120, lines_limit: 50, lines_offset: 0, scope_limited: true,
        lines: [{ id: "line", employee_display_name: "Kim", employee_number: "D011", gross_won: 432100, net_won: null }],
        calculation: calculated ? { calculated_lines: 113, blocked_lines: 7, total_gross_won: 432100, total_net_won: null } : null,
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
    // The list states its rows and totals; no standing sentence explains them.
    expect((await page.locator("[data-pattern=month-grid]").innerText()).split("\n").filter(line => line.endsWith("."))).toEqual([]);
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
    // One line is loaded; the count is the server's, over the whole register.
    const uncalculated = page.locator("dl > div").filter({ has: page.getByText(t("payroll.employee.notComputed"), { exact: true }).and(page.locator("dt")) }).locator("dd");
    await expect(uncalculated).toHaveText(t("payroll.run.personCount", { count: 7 }));
    await checkLayout(page.getByText(/Kim D011/));
    calculated = false;
    await page.goto(h.url + "?pay");
    await link.click();
    await expect(uncalculated).toHaveText(t("payroll.run.personCount", { count: 120 }), { timeout: 15000 });
    expect(seen).toEqual(new Set(["GET /api/v1/access/me", "GET " + month, "GET " + runs, "GET " + runs + "/" + run.id]));
  } finally {
    await h.close();
  }
}, 60_000);

test("a link to a person reads on until they are found, or says they are not available here", async () => {
  await loadCatalog("ko");
  const h = await startHarness("department-person", code);
  const { page } = h;
  try {
    const minutes = { recognised: 455, unrecognised: 5, not_worked: 0 };
    // Full pages, so the table's own end-of-list loading never reaches the person.
    const names = ["Kim", "Lee", "Park"];
    let requests: string[] = [];
    let broken = "";
    await page.route("**/api/v1/**", route => {
      const url = new URL(route.request().url());
      if (url.pathname === "/api/v1/release-toggles") return route.fulfill({ json: { items: [] } });
      if (url.pathname === "/api/v1/access/me") return route.fulfill({ json: { is_ops: false, entries: [{
        grant_id: "hr_basic", domain: "hr_basic", level: "view", enforcement: "ENFORCED", scope: { kind: "DEPARTMENT" },
      }] } });
      requests.push(url.pathname + url.search);
      const cursor = url.searchParams.get("cursor") ?? "0";
      if (cursor === broken) return route.fulfill({ status: 503, json: { error: { code: "unavailable", message: "" } } });
      const name = names[Number(cursor)]!;
      return route.fulfill({ json: {
        month: "2026-12", people_total: 300, next_cursor: Number(cursor) < 2 ? String(Number(cursor) + 1) : null,
        rows: Array.from({ length: 100 }, (_, n) => ({
          employee_id: `${name}-${n}`, employee_number: `D${cursor}${n}`, name: `${name} ${n}`, totals: minutes,
          cells: [{ date: "2026-12-2" + cursor, ...minutes }],
        })),
      } });
    });
    const open = async (person: string) => {
      requests = [];
      await page.goto(h.url + "?person=" + person);
    };
    const back = page.getByRole("button", { name: new RegExp(t("attendanceRecords.back")) });
    const unavailable = page.getByText(t("attendanceRecords.scope.personUnavailable"), { exact: true });

    await open("Park-99");
    await expect(page.getByText(fmtDate("2026-12-22"))).toBeVisible({ timeout: 15000 });
    await expect(back).toHaveText(/Park 99/);

    // The page cannot tell a person outside the reader's scope from one who does not exist, and neither can the reader.
    const reads: string[][] = [];
    for (const person of ["outside-scope", "never-existed"]) {
      await open(person);
      await expect(unavailable).toBeVisible({ timeout: 15000 });
      await expect(page.getByRole("button", { name: "Kim 0" })).toHaveCount(0);
      expect(requests.join()).not.toContain(person);
      reads.push(requests);
    }
    expect(reads[1]).toEqual(reads[0]);
    await back.click();
    await expect(page.getByRole("button", { name: "Kim 0" })).toBeVisible();

    // A page that fails to load proves nothing about the person: stop, keep the list, and go on when asked.
    broken = "1";
    await open("Park-99");
    await expect(page.getByRole("button", { name: "Kim 0" })).toBeVisible({ timeout: 15000 });
    await expect(unavailable).toHaveCount(0);
    const failed = requests.length;
    await page.waitForTimeout(500);
    expect(requests).toHaveLength(failed);
    broken = "";
    await page.getByRole("button", { name: t("attendanceRecords.more", { shown: 100, total: 300 }) }).click();
    await expect(page.getByText(fmtDate("2026-12-22"))).toBeVisible();
  } finally {
    await h.close();
  }
}, 60_000);

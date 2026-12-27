// SPDX-License-Identifier: LicenseRef-Proprietary
import { test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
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
const entry = new URLSearchParams(search).get('at') ?? (search.includes('pay') ? '/payroll' : '/attendance?month=2026-12&tab=schedule' + search.replace('?', '&'));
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
    const theirs = "/api/v1/attendance/people/employee/month";
    let calculated = true;
    await page.route("**/api/v1/**", route => {
      const { pathname, searchParams } = new URL(route.request().url());
      if (pathname === "/api/v1/release-toggles") return route.fulfill({ json: { items: [] } });
      seen.add(route.request().method() + " " + pathname);
      if (pathname === "/api/v1/access/me") return route.fulfill({ json: { is_ops: false,
        entries: ["attendance", "pay"].map(domain => ({
          grant_id: domain, domain, level: "view", enforcement: "ENFORCED", scope: { kind: "DEPARTMENT" },
        })) } });
      if (pathname === month) return route.fulfill({ json: {
        month: searchParams.get("month"), people_total: 1, next_cursor: null, rows: [{
          employee_id: "employee", employee_number: "D011", name: "Kim", own: false, month_state: { state: "OPEN" },
          totals: { ...minutes, approved: 0, blocking: 0, decision: 0 },
          cells: [{ date: "2026-12-19", plan_kind: "WORK", ...minutes }],
        }],
      } });
      if (pathname === theirs) return route.fulfill({ json: {
        month: searchParams.get("month"), employee_id: "employee", employee_number: "D011", name: "Kim", month_state: { state: "OPEN" },
        provisional: true, totals: { ...minutes, approved: 0, blocking: 0, decision: 0 }, history: [],
        days: [{ date: "2026-12-19", plan: { kind: "WORK", holiday_work: false }, marks: [], entry: null, intervals: [], recognition: minutes }],
      } });
      if (pathname === runs) return route.fulfill({ json: { items: [run], offset: 0, limit: 50, total: 1 } });
      if (pathname === runs + "/" + run.id) return route.fulfill({ json: {
        run, lines_total: 120, lines_limit: 50, lines_offset: 0, scope_limited: true,
        lines: [{ id: "line", employee_display_name: "Kim", employee_number: "D011", gross_won: 432100, net_won: null }],
        calculation: null,
        lines_calculation: calculated ? { calculated_lines: 113, blocked_lines: 7, total_gross_won: 432100, total_net_won: null }
          : { calculated_lines: 0, blocked_lines: 120, total_gross_won: null, total_net_won: null },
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
    const person = page.getByRole("link", { name: "Kim" });
    await expect(person).toBeVisible({ timeout: 15000 });
    // The team's month and days, and neither the pages about a workplace nor a way to change anything.
    await expect(page.getByRole("link", { name: t("attendance.tab.day"), exact: true })).toBeVisible();
    for (const tab of ["schedule", "overtime", "issues", "close", "import"] as const) await expect(page.getByRole("link", { name: t(`attendance.tab.${tab}`), exact: true })).toHaveCount(0);
    await checkLayout(person);
    await page.setViewportSize({ width: 1440, height: 844 });
    await page.getByRole("gridcell", { name: /2026-12-19/ }).dblclick();
    await page.keyboard.type("9-18");
    await expect(page.getByRole("textbox")).toHaveCount(0);
    await person.click();
    await expect(page.getByRole("heading", { name: /Kim D011/ })).toBeVisible();
    await expect(page.getByText("7:35").first()).toBeVisible();
    await page.goto(h.url + "?pay");
    const link = page.getByRole("link", { name: /2026/ });
    await expect(link).toBeVisible({ timeout: 15000 });
    await checkLayout(link);
    await link.click();
    await expect(page.getByText(/Kim D011/)).toBeVisible({ timeout: 15000 });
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
    expect(seen).toEqual(new Set(["GET /api/v1/access/me", "GET " + month, "GET " + theirs, "GET " + runs, "GET " + runs + "/" + run.id]));
  } finally {
    await h.close();
  }
}, 60_000);

test("a register narrowed to a workplace totals the lines it lists, and nothing when the server cannot say", async () => {
  await loadCatalog("ko");
  const h = await startHarness("department-register", code);
  const { page } = h;
  try {
    const id = "00000000-0000-4000-8600-000000000011";
    const workplace = "00000000-0000-4000-8200-000000000001";
    const figures = (blocked: number, gross: number | null) => ({ calculated_lines: 2, blocked_lines: blocked,
      total_gross_won: gross, total_deductions_won: gross && gross / 10, total_net_won: gross && (gross * 9) / 10 });
    let linesCalculation: ReturnType<typeof figures> | undefined = figures(0, 5_000_000);
    await page.route("**/api/v1/**", route => {
      const { pathname, searchParams } = new URL(route.request().url());
      if (pathname === "/api/v1/release-toggles") return route.fulfill({ json: { items: [] } });
      if (pathname === "/api/v1/access/me") return route.fulfill({ json: { is_ops: false, entries: [{
        grant_id: "pay", domain: "pay", level: "view", enforcement: "ENFORCED", scope: { kind: "DEPARTMENT" },
      }] } });
      if (pathname !== "/api/v1/payroll/runs/" + id || searchParams.get("workplace_id") !== workplace) return route.fulfill({ status: 403, json: {} });
      return route.fulfill({ json: {
        run: { id, kind: "REGULAR", period_start: "2026-12-01", period_end: "2026-12-31", pay_date: "2027-01-10", status: "CALCULATED" },
        lines_total: 2, lines_limit: 50, lines_offset: 0, scope_limited: true,
        lines: ["Kim", "Lee"].map(name => ({ id: name, employee_display_name: name, employee_number: "", gross_won: 2_500_000, net_won: 2_250_000 })),
        // Everyone the reader may see, two of them not calculated: never this register's figures.
        calculation: figures(2, 9_000_000), lines_calculation: linesCalculation,
      } });
    });
    const totals = page.locator("dl > div");
    const read = async () => {
      await page.goto(h.url + "?at=" + encodeURIComponent(`/payroll/runs/${id}?workplace=${workplace}`));
      await expect(page.getByText("Kim")).toBeVisible({ timeout: 15000 });
      return totals.locator("dd").allInnerTexts();
    };
    expect(await read()).toEqual(["5,000,000", "500,000", "4,500,000"].map(won => t("payroll.employee.won", { amount: won }))
      .concat(t("payroll.run.personCount", { count: 0 })));
    // An older server answers no figures for the narrowed lines: none is shown, least of all everyone's.
    linesCalculation = undefined;
    expect(await read()).toEqual([]);
    await expect(page.getByText(/9,000,000|8,100,000/)).toHaveCount(0);
  } finally {
    await h.close();
  }
}, 60_000);

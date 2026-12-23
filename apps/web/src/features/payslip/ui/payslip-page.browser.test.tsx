// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, test } from "vitest";
import { expect } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtMonth, fmtNumber } from "@console/i18n/format";
import { startHarness } from "../../../lib/browser-test";

const CODE = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure, session } from '@console/api';
import { i18n, loadCatalog } from '@console/i18n';
import { queryDefaults } from '/apps/web/src/lib/react/query-defaults.ts';
import { PayslipPage } from '/apps/web/src/features/payslip/ui/payslip-page.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
const claims = { sub: 'reader', org: 'tenant', platform: false, roles: [], read_only: false };
session.set({ access_token: 'local.' + btoa(JSON.stringify(claims)) + '.test', privacy_consent_accepted: true });
i18n.set('ko');
await loadCatalog();
const root = createRootRoute();
const page = createRoute({ getParentRoute: () => root, path: '/payslips', component: PayslipPage });
const attendance = createRoute({ getParentRoute: () => root, path: '/me/attendance' });
const month = new URLSearchParams(location.search).get('month');
const history = createMemoryHistory({ initialEntries: ['/payslips' + (month ? '?month=' + month : '')] });
window.back = () => history.back();
window.forward = () => history.forward();
const router = createRouter({ routeTree: root.addChildren([page, attendance]), history });
const client = new QueryClient({ defaultOptions: { queries: { ...queryDefaults, retryDelay: 0 } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;

const doc = (month: string, payDate: string) => ({
  id: `doc-${month}`, recipient_user_id: "reader", kind: "payslip", title: month, locked: false, created_at: `${payDate}T00:00:00Z`,
  payslip_meta: { attribution_month: month, period_start: `${month}-01`, period_end: `${month}-28`, pay_date: payDate, gross_won: 3_000_000, net_won: 2_900_000 },
});
const docs = [doc("2026-10", "2026-11-25"), doc("2026-08", "2026-09-25")];
const detail = (id: string) => {
  const item = docs.find(row => row.id === id)!;
  return { ...item, payload: { ...item.payslip_meta, base_pay_won: 3_000_000, deductions: [{ code: "NATIONAL_PENSION", label_ko: "Pension", amount_won: 100_000 }], total_deductions_won: 100_000 } };
};

let h: Awaited<ReturnType<typeof startHarness>>;
/** How many of the next breakdown reads of August fail. */
let failing = 0;
let reads = 0;
beforeAll(async () => {
  await loadCatalog("ko");
  i18n.set("ko");
  h = await startHarness("payslip-page", CODE);
  h.page.setDefaultTimeout(9000);
  await h.page.route(url => url.pathname.startsWith("/api/"), route => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/api/v1/me/inbox-docs") return route.fulfill({ json: { items: docs, next_cursor: null } });
    if (path === "/api/v1/access/me") return route.fulfill({ json: { is_ops: false, entries: [] } });
    if (path === "/api/v1/access/granters") return route.fulfill({ json: { count: 0, names: [] } });
    if (!path.startsWith("/api/v1/me/inbox-docs/")) return route.abort();
    const id = path.split("/").at(-1)!;
    if (id === "doc-2026-08") {
      reads++;
      if (failing > 0) { failing--; return route.fulfill({ status: 503, json: { code: "service_unavailable" } }); }
    }
    return route.fulfill({ json: detail(id) });
  });
}, 60_000);
afterAll(async () => { await h?.close(); });

beforeEach(() => {
  failing = 0;
  reads = 0;
});

const august = () => h.page.getByRole("row", { name: new RegExp(fmtMonth("2026-08")) }).first();
const open = async (query = "") => {
  await h.page.goto(h.url + query);
  await h.page.evaluate(() => localStorage.clear());
};

test("a row's PDF is read as often as the breakdown on screen, so one busy answer fails neither", async () => {
  const { page } = h;
  await page.setViewportSize({ width: 1440, height: 900 });
  await open();
  await expect(august()).toBeVisible();
  failing = 1;
  await august().getByRole("button").click();
  await expect(august()).toHaveAttribute("aria-selected", "true");
  await expect(page.locator('[data-pattern="register-totals"]')).toContainText(t("payslip.deduction.NATIONAL_PENSION"));
  await expect(page.getByRole("button", { name: t("payslip.desk.savePdf", { month: fmtMonth("2026-08", "name") }), exact: true })).toBeEnabled();
  expect(reads).toBe(2);
  await expect(page.getByRole("alert")).toHaveCount(0);
});

test("the reason a PDF was not saved leaves once the payslip is read, or another one is opened", async () => {
  const { page } = h;
  await page.setViewportSize({ width: 1440, height: 900 });
  await open();
  const unsaved = page.getByRole("alert").filter({ hasText: t("payslip.desk.unsaved") });
  failing = 3;
  await august().getByRole("button").click();
  await expect(unsaved).toBeVisible();
  await page.evaluate(() => (window as unknown as { back: () => void }).back());
  await expect(august()).toHaveAttribute("aria-selected", "false");
  await expect(unsaved).toHaveCount(0);
  // Coming back reads it again; nobody asked for a PDF this time.
  await page.evaluate(() => (window as unknown as { forward: () => void }).forward());
  await expect(august()).toHaveAttribute("aria-selected", "true");
  await expect(unsaved).toHaveCount(0);

  await open();
  failing = 3;
  await august().getByRole("button").click();
  await expect(unsaved).toBeVisible();
  await page.getByRole("button", { name: t("common.retry"), exact: true }).click();
  await expect(page.locator('[data-pattern="register-totals"]')).toContainText(t("payslip.deduction.NATIONAL_PENSION"));
  await expect(unsaved).toHaveCount(0);
});

test.each([
  { name: "a month with a payslip", query: "", fails: false, uncovered: true },
  { name: "a month without one", query: "?month=2026-09", fails: false, uncovered: false },
  { name: "a breakdown that cannot be read", query: "?month=2026-08", fails: true, uncovered: false },
])("hidden amounts are shown again from the keyboard on $name", async ({ query, fails, uncovered }) => {
  const { page } = h;
  await page.setViewportSize({ width: 390, height: 844 });
  await open(query);
  await page.evaluate(() => localStorage.setItem("console.hidePay", "on"));
  if (fails) failing = 100;
  await page.reload();
  const show = page.getByRole("button", { name: t("payslip.desk.show"), exact: true });
  await expect(show).toBeVisible();
  if (fails) await expect(page.getByRole("button", { name: t("common.retry"), exact: true })).toBeVisible();
  await show.focus();
  await page.keyboard.press("Enter");
  await expect(show).toHaveCount(0);
  if (uncovered) await expect(page.locator('[data-pattern="phone-statement"]')).toContainText(fmtNumber(2_900_000));
  expect(await page.evaluate(() => document.activeElement?.closest('[data-pattern="phone-statement"]') !== null)).toBe(true);
});

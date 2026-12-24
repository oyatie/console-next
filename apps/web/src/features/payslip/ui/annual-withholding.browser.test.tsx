// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { i18n, loadCatalog, t } from "@console/i18n";
import { fmtNumber } from "@console/i18n/format";
import { openBrowserTestPage, startHarness } from "../../../lib/browser-test";

const CODE = `
import { createElement as e, useState } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRouter, RouterContextProvider } from '@tanstack/react-router';
import { configure, session } from '@console/api';
import { i18n, loadCatalog } from '@console/i18n';
import { useHiddenPay } from '/apps/web/src/features/payslip/ui/hidden-pay.tsx';
import { PastPayslipsDialog } from '/apps/web/src/features/payslip/ui/past-payslips-dialog.tsx';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
const claims = { sub: 'sender', org: 'tenant', platform: false, roles: [], read_only: false };
session.set({ access_token: 'local.' + btoa(JSON.stringify(claims)) + '.test', privacy_consent_accepted: true });
i18n.set(location.search.includes('english') ? 'en' : 'ko');
await loadCatalog();
const router = createRouter({ routeTree: createRootRoute(), history: createMemoryHistory({ initialEntries: ['/'] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
window.refetchReads = () => client.refetchQueries({ type: 'active' });
const items = [{ id: 'current', title: '2026-06', payslip_meta: { attribution_month: '2026-06' } }];
function History() {
  const [open, setOpen] = useState(true);
  const [doc, select] = useState('');
  const { pay } = useHiddenPay();
  return e('div', {}, e('button', { id: 'history', onClick: () => setOpen(true) }, doc),
    e(PastPayslipsDialog, { open, items, pay, activeId: 'current', onSelect: item => { select(item.id); setOpen(false); }, onClose: () => setOpen(false) }));
}
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client },
  e(RouterContextProvider, { router }, e(History))));
`;

let h: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  await loadCatalog("ko");
  h = await startHarness("annual-withholding", CODE);
  h.page.setDefaultTimeout(9000);
}, 60_000);
afterAll(async () => { await h?.close(); });

test.each(["ko", "en"] as const)("yearly withholding is private, exact and recoverable on mobile in %s", async locale => {
  await loadCatalog(locale);
  i18n.set(locale);
  const { page } = h;
  await page.setViewportSize({ width: 390, height: 844 });
  const reviews: string[] = [];
  const service = (url: URL) => url.pathname.startsWith("/api/");
  const amounts = { gross_won: 7654321, income_tax_won: 34560, local_income_tax_won: 3456 };
  const value = (amount: number) => t("payslip.netAmount", { amount: fmtNumber(amount) });
  let unavailable = false;
  const employer = (id: string, year: number, name: string | null = "Example") => ({
    legal_entity_id: id, company: name, amounts,
    receipts: [{ document_id: id, calculation_version: 2, month: year + "-06", amounts }],
  });
  await page.route(service, route => {
    const url = new URL(route.request().url());
    if (url.pathname === "/api/v1/access/me") return route.fulfill({ json: { is_ops: false, entries: [] } });
    if (url.pathname === "/api/v1/access/granters") return route.fulfill({ json: { count: 0, names: [] } });
    if (url.pathname !== "/api/v1/payroll/payslips/me/annual") return route.abort();
    reviews.push(route.request().method() + " " + url.pathname + url.search);
    const year = Number(url.searchParams.get("year"));
    if (unavailable) return route.fulfill({ status: 500, json: { code: "INTERNAL" } });
    if (year === 2022) return route.fulfill({ status: 403, json: { code: "FORBIDDEN" } });
    return route.fulfill({ json: {
      year: year === 2023 ? 2026 : year, unresolved_count: year === 2025 ? 1 : 0,
      employers: year === 2024 ? [] : [employer("current", year), employer("outside-page", year, null)],
    } });
  });
  try {
    const button = (name: string) => page.getByRole("button", { name, exact: true });
    const open = button(t("payslip.annual.open"));
    const prev = button(t("attendanceHolidays.year.prev"));
    const next = button(t("attendanceHolidays.year.next"));
    const total = page.getByText(value(amounts.gross_won), { exact: true });
    const company = page.getByRole("heading", { level: 3 });
    const mismatch = page.getByText(t("payslip.annual.mismatch"));
    const dialog = page.getByRole("dialog");
    await openBrowserTestPage(page, h.url + (locale === "en" ? "?english" : ""), open);
    expect(reviews).toEqual([]);
    await open.press("Enter");
    await expect(company).toHaveText(["Example", t("payslip.annual.unnamed")]);
    // An exit settlement issues no payslip, so the totals say that they leave it out.
    await expect(page.getByText(t("payslip.annual.scope"))).toContainText(t("payroll.create.kind.EXIT_SETTLEMENT"), { ignoreCase: true });
    expect(reviews).toEqual(["GET /api/v1/payroll/payslips/me/annual?year=2026"]);
    await expect(total.first()).toBeVisible();
    expect(await dialog.evaluate(node => node.scrollWidth <= node.clientWidth)).toBe(true);
    await prev.click();
    await expect(page.getByText(t("payslip.annual.partial", { count: "1" }))).toBeVisible();
    await expect(company).toHaveCount(0);
    await expect(total).toHaveCount(0);
    await prev.click();
    await expect(page.getByText(t("payslip.annual.empty"))).toBeVisible();
    await expect(company).toHaveCount(0);
    await prev.click();
    await expect(mismatch).toBeVisible();
    await expect(total).toHaveCount(0);
    const refused = page.waitForResponse(response => response.status() === 403);
    await prev.click();
    await refused;
    await expect(page.getByText(t("common.denied.mine.none"))).toBeVisible();
    await expect(company).toHaveCount(0);
    await expect(total).toHaveCount(0);
    await expect(next).toBeEnabled();
    await button(t("payslip.past.close")).click();
    await page.locator("#history").click();
    await expect(open).toBeVisible();
    await open.click();
    await expect(company).toHaveCount(2);
    // A read that fails on refresh keeps this year's answer; no other year arrived.
    unavailable = true;
    await page.evaluate(() => (window as unknown as { refetchReads: () => unknown }).refetchReads());
    await expect(page.getByText(t("common.read.stale"))).toBeVisible();
    await expect(mismatch).toHaveCount(0);
    await expect(company).toHaveCount(2);
    unavailable = false;
    const summaries = dialog.locator("summary");
    await summaries.first().press("Enter");
    await summaries.last().press("Enter");
    await expect(dialog.getByText(value(amounts.income_tax_won), { exact: true })).toHaveCount(4);
    await expect(dialog.getByText(value(amounts.local_income_tax_won), { exact: true })).toHaveCount(4);
    const select = button(t("payslip.annual.view"));
    await expect(select).toHaveCount(1);
    await select.click();
    await expect(page.locator("#history")).toHaveText("current");
  } finally {
    i18n.set("ko");
    await page.unroute(service);
  }
}, 45_000);

// SPDX-License-Identifier: LicenseRef-Proprietary
import { chromium, expect as element, type Browser, type Page } from "@playwright/test";
import { afterAll, afterEach, beforeAll, beforeEach, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { pickerTestServer } from "../server-picker/browser-test";

let server: Awaited<ReturnType<typeof pickerTestServer>>;
let browser: Browser;
let page: Page;
/** One for each test, still empty. */
let windows: Page[];
beforeAll(async () => {
  await loadCatalog("ko");
  server = await pickerTestServer("sheet-links", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
    import { Link, createMemoryHistory, createRootRoute, createRouter, RouterProvider, useLocation } from '@tanstack/react-router';
    import { loadCatalog } from '@console/i18n';
    import { AssignSheet } from '/apps/web/src/features/attendance/ui/assign-sheet.tsx';
    import { DockSheet } from '/apps/web/src/ui/dock-sheet/dock-sheet.tsx';
    import { Sheet } from '/apps/web/src/ui/sheet/sheet.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('ko');
    const kind = new URLSearchParams(location.search).get('kind');
    function Form() {
      const [pending, setPending] = useState(false);
      const [typed, setTyped] = useState('');
      window.send = setPending;
      return h(kind === 'dock' ? DockSheet : Sheet, { open: true, title: 'Form', onClose() {}, pending, dirty: typed !== '', consequence: 'Saved at once', actions: null,
        notice: h('p', null, h(Link, { to: '/elsewhere' }, 'Elsewhere'), h('a', { href: '/elsewhere', target: '_blank', rel: 'noopener' }, 'New tab'), h('a', { href: '/sheet-links', download: 'file.html' }, 'File')) },
        h('input', { 'aria-label': 'Reason', value: typed, onChange: e => setTyped(e.target.value) }));
    }
    function Page() {
      const { pathname } = useLocation();
      return h('main', null, h('output', { id: 'at' }, pathname), pathname !== '/' ? null
        : kind === 'assign' ? h(AssignSheet, { targets: [{ kind: 'LEGAL_ENTITY', id: 'entity', name: 'Entity' }], patterns: [{ id: 'office', name: 'Office', kind: 'FIXED', status: 'ACTIVE' }], onClose() {}, onAssigned() {} })
        : h(Form));
    }
    const router = createRouter({ routeTree: createRootRoute({ component: Page, notFoundComponent: () => null }), history: createMemoryHistory({ initialEntries: ['/'] }) });
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router })));
  `);
  browser = await chromium.launch();
  windows = await Promise.all(Array.from({ length: 4 }, () => browser.newPage({ viewport: { width: 1280, height: 900 } })));
}, 60_000);
beforeEach(() => { page = windows.pop()!; });
afterEach(async () => { await page.close(); });
afterAll(async () => { await browser?.close(); await server?.close(); });

const open = (kind: string) => page.goto(`${server.resolvedUrls!.local[0]}sheet-links?kind=${kind}`);
const at = () => page.locator("#at");
const said = (id: "composer.unsaved" | "composer.held") => page.getByText(t(id), { exact: true });

test("what became of an assignment with an unknown outcome opens at once", async () => {
  await page.route("**/api/v1/attendance/schedule/layers/preview", route => route.fulfill({ json: { people_in_scope: 1, people_changed: 1, kept: [], closed_months: [], past_from: false, night_work: false, weekly_minutes: 2400, unscheduled_after: 0, refusals: [] } }));
  await page.route("**/api/v1/attendance/schedule/layers", route => route.fulfill({ status: 500, json: { error: { code: "internal", message: "" } } }));
  await open("assign");
  const sheet = page.getByRole("dialog");
  await sheet.getByLabel(t("attendanceSchedule.assign.pattern")).selectOption("office");
  await sheet.getByRole("textbox", { name: t("attendanceSchedule.assign.from") }).fill("2030-01-07");
  await sheet.getByRole("radio", { name: new RegExp(`^${t("attendance.reason.STANDARD")}`) }).press("Space");
  await sheet.getByRole("button", { name: /1/ }).last().click();
  await sheet.getByRole("link", { name: t("requestOutcome.open"), exact: true }).click();
  await element(at()).toHaveText(/^\/requests\//);
});

test.each(["sheet", "dock"])("a link pressed while a save is under way says when it can be followed (%s)", async kind => {
  await open(kind);
  const link = page.getByRole("link", { name: "Elsewhere", exact: true });
  await element(link).toBeVisible();
  await page.evaluate(() => (window as unknown as { send: (on: boolean) => void }).send(true));
  await element(page.getByRole("button", { name: t("uiSheet.close"), exact: true })).toBeDisabled();
  await element(said("composer.held")).toHaveCount(0);
  await link.click();
  await element(said("composer.held")).toBeVisible();
  await element(at()).toHaveText("/");
  await page.evaluate(() => (window as unknown as { send: (on: boolean) => void }).send(false));
  await element(said("composer.held")).toHaveCount(0);
  await link.click();
  await element(at()).toHaveText("/elsewhere");
});

test("a new tab, a download and a press with Alt keep the form, so none of them asks", async () => {
  await open("sheet");
  await page.getByLabel("Reason").fill("Typed");
  const [tab] = await Promise.all([page.waitForEvent("popup"), page.getByRole("link", { name: "New tab", exact: true }).click()]);
  await tab.close();
  await Promise.all([page.waitForEvent("download"), page.getByRole("link", { name: "File", exact: true }).click()]);
  const link = page.getByRole("link", { name: "Elsewhere", exact: true });
  await link.click({ modifiers: ["Alt"] });
  await element(said("composer.unsaved")).toHaveCount(0);
  await element(page.getByLabel("Reason")).toHaveValue("Typed");
  await link.click();
  await element(said("composer.unsaved")).toBeVisible();
  await element(at()).toHaveText("/");
  await link.click();
  await element(at()).toHaveText("/elsewhere");
});

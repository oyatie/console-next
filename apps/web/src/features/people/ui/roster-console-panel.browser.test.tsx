// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";
import { modules, screenAccess } from "../../../../../../e2e/mock/fixtures";
import { setupConsoleSaeonPeople } from "../../../../../../e2e/mock/people-saeon";
import { mockRoute } from "../../../../../../e2e/mock/route";
import { SAEON_HERO_ID, saeonEmployeeDetail } from "../../../../../../e2e/mock/saeon";

let mounted: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "roster-console-panel-test",
    readySelector: "[data-ready]",
    viewport: { width: 1440, height: 900 },
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { loadCatalog } from '@console/i18n';
      import { RosterConsolePanel } from '/apps/web/src/features/people/ui/roster-console-panel.tsx';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      // The pane opens once the test has set up its reads, at the record pane's width.
      let open;
      window.openPane = id => open(id);
      function Pane() {
        const [id, setId] = useState();
        open = setId;
        // The page counts as drawn once its main has a box.
        if (!id) return h('main', { 'data-ready': '', style: { minHeight: 1 } });
        const root = createRootRoute({ component: () => h('aside', { style: { width: 439 } }, h(RosterConsolePanel, { id, today: '2026-11-20' })) });
        const router = createRouter({ routeTree: root, history: createMemoryHistory({ initialEntries: ['/'] }) });
        return h('main', { 'data-ready': '' }, h(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) }, h(RouterProvider, { router })));
      }
      createRoot(document.getElementById('root')).render(h(Pane));
    `,
  });
  await setupConsoleSaeonPeople(mounted.page);
  // Pay is in use too and this reader keeps it, so the pane offers both tabs that read their month.
  await mockRoute(mounted.page, "get", "/api/v1/onboarding/modules", { status: 200, json: [...modules.ready, { key: "payroll", ready: true, unblock: null }] });
  const access = screenAccess("/people");
  const entries = ["/people", "/people/certificates", "/attendance", "/payroll/employees/$employeeId"].flatMap(path => screenAccess(path).entries);
  await mockRoute(mounted.page, "get", "/api/v1/access/me", { status: 200, json: { ...access, entries } });
  // A leave balance on record, so the month the attendance tab reads lands as rows beside it.
  const detail = saeonEmployeeDetail(SAEON_HERO_ID);
  await mockRoute(mounted.page, "get", "/api/v1/employees/{id}", { status: 200, json: { ...detail, employee: { ...detail.employee, leave_remaining: "9.5" } } });
}, 60_000);
afterAll(async () => {
  await mounted?.close();
});

// The exit and cancel actions sit under the tab body. The attendance and pay tabs read their month only when pressed, and the row each
// read adds landed after the press: drawn in between, the end actions then moved down under the pointer.
test.each([
  { tab: "people.panel.tab.attendance", read: /\/api\/v1\/attendance\/people\/[^/]+\/month\?/ },
  { tab: "people.panel.tab.payroll", read: /\/api\/v1\/payroll\/employees\/[^/]+\/payslip-draft\?/ },
] as const)("pressing a tab whose read is pending never draws the end actions where they will move from ($tab)", async ({ tab, read }) => {
  const { page } = mounted;
  const held = Promise.withResolvers<void>();
  await page.route(read, async route => { await held.promise; await route.fallback(); });
  try {
    await page.evaluate(id => (window as unknown as { openPane: (id: string) => void }).openPane(id), SAEON_HERO_ID);
    const ends = page.getByRole("navigation", { name: t("crud.person.ends"), exact: true });
    await expect.poll(() => ends.getByText(t("crud.person.exit"), { exact: true }).count()).toBe(1);
    const frames = () => page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    const box = async () => (await ends.count()) ? ends.boundingBox() : null;
    const asked = page.waitForRequest(read);
    await page.getByRole("tab", { name: t(tab), exact: true }).click();
    await asked;
    await frames();
    const pending = await box();
    const answered = page.waitForResponse(read);
    held.resolve();
    await answered;
    await expect.poll(() => ends.getByText(t("crud.person.exit"), { exact: true }).count()).toBe(1);
    await frames();
    const settled = await box();
    expect(settled).not.toBeNull();
    // Not drawn while the read is pending, or drawn where they stay.
    if (pending) expect(pending).toEqual(settled);
  } finally {
    held.resolve();
    await page.unroute(read);
    await page.evaluate(() => (window as unknown as { openPane: (id?: string) => void }).openPane(undefined));
  }
});

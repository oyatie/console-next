// SPDX-License-Identifier: LicenseRef-Proprietary
import { test } from "vitest";
import { expect } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { startHarness } from "../lib/browser-test";

const code = `
import { createElement as e } from 'react';
import { createRoot } from 'react-dom/client';
import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
import { configure } from '@console/api';
import { loadCatalog } from '@console/i18n';
import { OrgTabs } from '/apps/web/src/routes/org-tabs.tsx';
import { AccessGate } from '/apps/web/src/reference/authz/ui/access-gate.tsx';
import { readRequirement } from '/apps/web/src/routes/route-reads.ts';
import '/apps/web/src/app.css';
configure({ baseUrl: location.origin, refresh: { kind: 'cookie' }, passkeys: { get: async () => null, create: async () => null } });
await loadCatalog('ko');
const root = createRootRoute();
const app = createRoute({ id: 'app', getParentRoute: () => root });
const org = createRoute({ path: 'org', getParentRoute: () => app,
  component: () => e(AccessGate, { ...readRequirement('/org'), layout: 'list' }, e(OrgTabs)) });
const router = createRouter({ routeTree: root.addChildren([app.addChildren([org])]), history: createMemoryHistory({ initialEntries: ['/org'] }) });
const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
createRoot(document.getElementById('root')).render(e(QueryClientProvider, { client }, e(RouterProvider, { router })));
`;

test("department readers can search their current chart without a legal entity or history read", async () => {
  await loadCatalog("ko");
  const h = await startHarness("department-chart", code);
  const { page } = h;
  try {
    const seen: string[] = [];
    const unit = (id: string, name: string, kind: string, headcount: number, children: object[] = []) =>
      ({ id, name, kind, headcount, children, direct_headcount: children.length ? 0 : headcount, dispatched_headcount: 0, chips: [] });
    // Ancestors outside the grant arrive without a name.
    const tree = unit("company", "", "LEGAL_ENTITY", 11, [unit("main", "", "WORKPLACE", 11, [
      unit("accounting", "Accounting", "DEPARTMENT", 7), unit("planning", "Planning", "DEPARTMENT", 4),
    ])]);
    await page.setViewportSize({ width: 390, height: 844 });
    await page.route("**/api/v1/**", route => {
      const path = new URL(route.request().url()).pathname;
      if (path === "/api/v1/release-toggles") return route.fulfill({ json: { items: [] } });
      seen.push(path);
      if (path === "/api/v1/access/me") return route.fulfill({ json: { is_ops: false, entries: [{
        grant_id: "grant", domain: "org", level: "view", enforcement: "ENFORCED", scope: { kind: "DEPARTMENT" },
      }] } });
      if (path === "/api/v1/org-structure")
        return route.fulfill({ json: { tenant_name: "Tenant", phase: "OPERATING", entities: [tree], unplaced: [] } });
      return route.fulfill({ status: 403, json: {} });
    });
    await page.goto(h.url);
    const search = page.getByRole("searchbox");
    await expect(search).toBeVisible({ timeout: 15000 });
    await expect(page.getByText("Planning")).toBeVisible();
    await expect(page.getByText(t("structure.department.outside"))).toHaveCount(2);
    await search.fill("acc");
    await expect(page.getByText("Accounting")).toBeVisible();
    await expect(page.getByText("Planning")).toHaveCount(0);
    await expect(page.getByText(t("structure.selection.people", { people: 11 }))).toHaveCount(2);
    await expect(page.getByText(t("structure.head.missing"))).toHaveCount(0);
    await expect(page.getByText(t("structure.tab.entities"))).toHaveCount(0);
    await search.fill("absent");
    await expect(page.getByText(t("structure.find.none", { q: "absent" }))).toBeVisible();
    expect(new Set(seen)).toEqual(new Set(["/api/v1/access/me", "/api/v1/org-structure"]));
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  } finally {
    await h.close();
  }
}, 60_000);

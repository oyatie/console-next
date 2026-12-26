// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { dropRoutes, openBrowserTestPage, startHarness } from "../../../lib/browser-test";

let mounted: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  mounted = await startHarness("bulk-move-page", `
    import React from "react";
    import { createRoot } from "react-dom/client";
    import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
    import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
    import { i18n, loadCatalog } from "@console/i18n";
    import { BulkMovePage } from "/apps/web/src/features/org/ui/bulk-move-page.tsx";
    import "/apps/web/src/app.css";
    await loadCatalog("en");
    i18n.set("en");
    // Where the section below the tree stands each time the page changes, read before the change is painted.
    window.__tops = [];
    new MutationObserver(() => {
      const top = document.getElementById("bulk-what")?.getBoundingClientRect().top;
      if (top !== undefined && top !== window.__tops.at(-1)) window.__tops.push(top);
    }).observe(document.body, { childList: true, subtree: true });
    const root = createRootRoute();
    const app = createRoute({ getParentRoute: () => root, id: "app" });
    const move = createRoute({ getParentRoute: () => app, path: "/org/move", component: BulkMovePage });
    const router = createRouter({ routeTree: root.addChildren([app.addChildren([move])]), history: createMemoryHistory({ initialEntries: ["/org/move?ids=sales"] }) });
    createRoot(document.getElementById("root")).render(
      React.createElement(QueryClientProvider, { client: new QueryClient({ defaultOptions: { queries: { retry: false } } }) }, React.createElement(RouterProvider, { router })));
  `);
}, 60_000);
afterAll(async () => { await mounted?.close(); });

const node = (id: string, kind: string, name: string, children: unknown[] = []) =>
  ({ id, kind, name, children, headcount: 0, direct_headcount: 0, dispatched_headcount: 0, chips: [], version: 1 });
const reads: Record<string, unknown> = {
  "/api/v1/org-structure": { phase: "OPERATING", tenant_name: "Hanbit", entities: [node("entity", "LEGAL_ENTITY", "Hanbit Foods", [
    { ...node("seoul", "WORKPLACE", "Seoul office", [node("sales", "DEPARTMENT", "Sales"), node("support", "DEPARTMENT", "Support")]), org_unit_id: "seoul-unit" },
    { ...node("busan", "WORKPLACE", "Busan plant", [node("packing", "DEPARTMENT", "Packing")]), org_unit_id: "busan-unit" },
  ])] },
  "/api/v1/org-units": { items: [], draftableIds: ["seoul-unit", "busan-unit", "sales", "support", "packing"] },
};

for (const late of [...Object.keys(reads), "/bulk-move-console.tsx"])
  test(`what is below the target tree stands still when ${late} lands last`, async () => {
    const { page, url } = mounted;
    await dropRoutes(page);
    let release = () => {};
    const held = new Promise<void>(done => { release = done; });
    const landed: string[] = [];
    await page.route(({ pathname }) => pathname.startsWith("/api/") || pathname.endsWith(late), async route => {
      const { pathname } = new URL(route.request().url());
      if (pathname.endsWith(late)) await held;
      if (!pathname.startsWith("/api/")) return route.continue();
      await route.fulfill({ json: reads[pathname] ?? { items: [] } });
      landed.push(pathname);
    });
    const opening = openBrowserTestPage(page, url, page.getByRole("row", { name: /^Packing/ }));
    await element.poll(() => landed).toEqual(element.arrayContaining(Object.keys(reads).filter(read => read !== late)));
    release();
    await opening;
    element(await page.evaluate(() => (window as unknown as { __tops: number[] }).__tops)).toHaveLength(1);
  });

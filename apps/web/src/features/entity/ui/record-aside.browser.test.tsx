// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage } from "../../../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/record-aside-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "record-aside-test",
      resolveId: id => id === "/aside-test.tsx" ? "\0aside-test.tsx" : undefined,
      load: id => id === "\0aside-test.tsx" ? `
        import React from 'react';
        import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
        import { createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
        import { loadCatalog } from '@console/i18n';
        import '/apps/web/src/app.css';
        import { EntityRecord } from '/apps/web/src/features/entity/ui/entity-record.tsx';
        import { entityQuery, entityEndQuery, entityHistoryQuery, entityDocumentsQuery, registrationChecksQuery } from '/apps/web/src/features/entity/api.ts';
        import { checklistRef } from '/apps/web/src/reference/entity/api.ts';
        import { myAccessQuery } from '/apps/web/src/reference/authz/api.ts';
        await loadCatalog('ko');
        document.documentElement.dataset.experience = 'console';
        const client = new QueryClient({ defaultOptions: { queries: { enabled: false, retry: false } } });
        const seed = (q, data) => client.fetchQuery({ ...q, queryFn: async () => data });
        await seed(entityQuery('entity'), {
          id: 'entity', biz_kind: 'CORPORATION', can_manage: true,
          current: { name: 'Nuri Co', representatives: ['Kim Rep'], directors: [] },
          registrations: [{ id: 'reg-1', closed_on: null, brn: { value: '1234567890', display: '123-45-67890' }, current: { opened_on: '2020-01-01', business_types: [] }, verification: { status: 'UNVERIFIED' } }],
          workplaces: [], scheduled: [], identity_problems: [], name_reviews: [],
          regular_workers: { value: null, status: 'HOLD', live_headcount: 0, missing: [], basis: 'LSA_DECREE_7_2' },
        });
        await seed(checklistRef, { phase: 'OPERATING' });
        await seed(entityEndQuery('entity'), { delete: { allowed: false, refusal: null } });
        await seed(entityHistoryQuery('entity'), { items: [] });
        await seed(entityDocumentsQuery('entity'), { items: [] });
        await seed(registrationChecksQuery('reg-1'), { items: [], latest_status: null, latest_validate: null, availability: { available: true, reason: null } });
        window.__answerAccess = () => seed(myAccessQuery, { phase: 'OPERATING', is_ops: false, entries: [] });
        const root = createRootRoute();
        const app = createRoute({ getParentRoute: () => root, id: 'app' });
        const detail = createRoute({ getParentRoute: () => app, path: '/org/entities/$id', component: () => React.createElement(EntityRecord, { id: 'entity' }) });
        const router = createRouter({ routeTree: root.addChildren([app.addChildren([detail])]) });
        createRoot(document.getElementById('root')).render(React.createElement(QueryClientProvider, { client }, React.createElement(RouterProvider, { router })));
      ` : undefined,
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.route(url => !url.pathname.includes(".") && !url.pathname.startsWith("/@"), route => route.fulfill({
    contentType: "text/html", body: '<html lang="ko"><div id="root"></div><script type="module" src="/aside-test.tsx"></script></html>',
  }));
  // The seeded reads stay as seeded: a refetch never answers.
  await page.route(url => url.pathname.startsWith("/api/"), () => {});
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}org/entities/entity`, page.getByRole("heading", { name: "Nuri Co", level: 1 }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// The record locks itself while the reader's phase is unknown: drawn without its verbs then, the aside's registration
// check and close cards grew when the access read answered and moved everything below them (9 px).
test("an access read answering after the record is drawn moves nothing in its aside", async () => {
  const aside = page.locator("aside");
  const parts = aside.locator(":scope > *");
  await parts.first().waitFor();
  await page.evaluate(() => document.fonts.ready.then(() => undefined));
  const boxes = () => parts.evaluateAll(els => els.map(el => el.getBoundingClientRect().toJSON()));
  const before = await boxes();
  // While the phase is unknown the verbs are in place but cannot be pressed or reached.
  expect(await aside.getByRole("button").evaluateAll(els => els.map(el => el.textContent))).toEqual([]);
  expect(await aside.locator("button").count()).toBeGreaterThan(0);
  await page.evaluate(() => (window as unknown as { __answerAccess: () => Promise<unknown> }).__answerAccess());
  await page.getByRole("button", { name: t("nts.action.status"), exact: true }).waitFor();
  expect(await boxes()).toEqual(before);
});

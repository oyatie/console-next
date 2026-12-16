// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { expect as dom, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps } from "../../../lib/browser-test";

let server: ViteDevServer, browser: Browser, page: Page;
const TOTAL = 600;

beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/roster-bulk-reread-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve(".")] } },
    plugins: [{
      name: "roster-bulk-reread-test",
      resolveId: id => id === "/roster-bulk-reread-test.js" ? "\0roster-bulk-reread-test" : undefined,
      load: id => id === "\0roster-bulk-reread-test" ? `
        import { createElement as h } from 'react'; import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
        import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
        import { configure } from '@console/api'; import { loadCatalog } from '@console/i18n';
        import { RosterBulk } from '/apps/web/src/features/people/ui/roster-bulk';
        import { checklistRef } from '/apps/web/src/reference/entity/api';
        import { myAccessQuery } from '/apps/web/src/reference/authz/api';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        configure({ baseUrl:location.origin, refresh:{kind:'cookie'}, passkeys:{get:async()=>null,create:async()=>null} });
        const client = new QueryClient({ defaultOptions:{queries:{retry:false, refetchOnWindowFocus:false}} });
        client.setQueryData(checklistRef.queryKey, { phase:'SETUP', steps:[], done:0, total:0 });
        client.setQueryData(myAccessQuery.queryKey, { is_ops:false, entries:[{ grant_id:'g', role_name_ko:'held', domain:'hr_basic', level:'edit', enforcement:'ENFORCED', scope:{kind:'TENANT'} }] });
        window.rereadFilter = () => client.invalidateQueries({ queryKey:['/api/v1/employees'] });
        const everyone = { kind:'all', excluded:new Set() };
        const root = createRootRoute();
        const people = createRoute({ getParentRoute:()=>root, path:'people', component:() => h('main',null,h(RosterBulk,{ sel:everyone, rows:[], total:${TOTAL}, query:{}, onClear:()=>{} })) });
        const router = createRouter({ routeTree:root.addChildren([people]), history:createMemoryHistory({ initialEntries:['/people'] }) });
        createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client},h(RouterProvider,{router})));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (!req.url?.startsWith("/roster-bulk-reread-test?")) return next();
        res.setHeader("Content-Type", "text/html");
        res.end('<html lang="ko"><title>Bulk</title><div id="root"></div><script type="module" src="/roster-bulk-reread-test.js"></script></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage();
  let reads = 0;
  const people = Array.from({ length: TOTAL }, (_, i) => ({ id: `00000000-0000-4000-8000-${String(i).padStart(12, "0")}`, name: `Person ${i}` }));
  await page.route("**/api/v1/employees?**", async route => {
    // The second read of the filter answers late, so the sheet is open while it runs.
    if (reads++ > 0) await new Promise(done => setTimeout(done, 1500));
    await route.fulfill({ json: { items: people, next_cursor: null, total: TOTAL } });
  });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// A select-all's sheet keeps the people it opened with: a later re-read of the filter (a focus, another tab's change) must
// not close the open sheet and drop what was in it.
test("an open bulk cancel sheet stays open while the filter is read again", async () => {
  const url = server.resolvedUrls!.local[0]!;
  await page.goto(`${url}roster-bulk-reread-test?run`);
  await page.getByRole("button", { name: t("crud.bulkCancel.open", { count: TOTAL }), exact: true }).click();
  const sheet = page.getByRole("dialog", { name: t("crud.bulkCancel.title", { count: TOTAL }), exact: true });
  await dom(sheet).toBeVisible();
  // The re-read is left running (it answers 1.5 s later); the sheet is checked once, while it runs.
  await page.evaluate(() => void (window as unknown as { rereadFilter: () => Promise<void> }).rereadFilter());
  await page.waitForTimeout(500);
  expect(await sheet.isVisible()).toBe(true);
}, 60_000);

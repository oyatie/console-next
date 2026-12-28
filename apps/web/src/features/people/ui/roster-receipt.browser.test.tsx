// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { expect as dom, type Browser, type Page, type Route } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps } from "../../../lib/browser-test";

let server: ViteDevServer, browser: Browser, page: Page;
const address = () => `${server.resolvedUrls!.local[0]}roster-receipt-test`;
const RECEIPT = "3 people transferred as of 2026-12-11";
type ReceiptStore = { bulkReceipt: { peek: () => unknown } };
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/roster-receipt-test", logLevel: "error",
    define: { "process.env.VIRT_ON": "true" }, optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "roster-receipt-test",
      resolveId: id => id === "/roster-receipt-test.js" ? "\0roster-receipt-test" : undefined,
      load: id => id === "\0roster-receipt-test" ? `
        import { createElement as h } from 'react'; import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
        import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
        import { configure } from '@console/api'; import { loadCatalog } from '@console/i18n';
        import { RosterPage } from '/apps/web/src/features/people/ui/roster-page';
        import { bulkReceipt } from '/apps/web/src/features/people/api/bulk-receipt';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        // A bulk appointment recorded on the appointments tab, handed to the roster before it mounts.
        window.bulkReceipt = bulkReceipt;
        bulkReceipt.hand(${JSON.stringify(RECEIPT)}, [{ id: 'batch', count: 3 }]);
        configure({ baseUrl:location.origin, refresh:{kind:'cookie'}, passkeys:{get:async()=>null,create:async()=>null} });
        const client = new QueryClient({ defaultOptions:{queries:{retry:false}} });
        const root = createRootRoute(), app = createRoute({getParentRoute:()=>root,id:'app'});
        const people = createRoute({getParentRoute:()=>app,path:'people',validateSearch:search=>search,component:()=>[h('input',{key:'find','aria-label':'Find'}),h('main',{key:'main'},h(RosterPage,{manage:true}))],beforeLoad:()=>({peopleAccess:{unplaced:{domain:'hr_basic',level:'edit',tenant:true}}})});
        const router = createRouter({routeTree:root.addChildren([app.addChildren([people])]),history:createMemoryHistory({initialEntries:['/people?unit=department']})});
        createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client},h(RouterProvider,{router})));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url !== "/roster-receipt-test") return next();
        res.setHeader("Content-Type", "text/html");
        res.end('<html lang="ko"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Roster</title><div id="root"></div><script type="module" src="/roster-receipt-test.js"></script></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  await page.route("**/api/v1/**", route => {
    const path = new URL(route.request().url()).pathname;
    return route.fulfill({ json: path === "/api/v1/access/me" ? { is_ops: true, entries: [] } : path === "/api/v1/org-structure" ? { entities: [] } : { items: [] } });
  });
  // Every file of the page is built on its first read, which no test should wait for.
  await page.goto(address());
  await dom(page.locator("#people-title")).toBeVisible({ timeout: 45_000 });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// The control that recorded it stayed behind on the other tab, so a keyboard has no place on this page until the heading takes it.
test("a bulk receipt handed to the roster shows there once and puts focus on the heading, however late both are drawn", async () => {
  const code = Promise.withResolvers<void>(), reads = Promise.withResolvers<void>();
  const held = (until: Promise<void>) => async (route: Route) => { await until; await route.fallback(); };
  await page.route("**/roster-console.tsx*", held(code.promise));
  await page.route("**/api/v1/employees**", held(reads.promise));
  const heading = page.locator("#people-title");
  await page.goto(address());
  // Taken: left waiting, it would show again on the next roster this tab opens.
  await page.waitForFunction(() => (window as unknown as Partial<ReceiptStore>).bulkReceipt?.peek() === null);
  // Longer than a focus move waits for a heading that is not there.
  await page.waitForTimeout(1500);
  await dom(heading).toHaveCount(0);
  code.resolve();
  await dom(heading).toBeFocused();
  reads.resolve();
  await dom(page.getByRole("status").filter({ hasText: RECEIPT })).toBeVisible();
  await dom(heading).toBeFocused();
});

test("somebody already typing elsewhere keeps the focus when the list comes late with a receipt", async () => {
  const code = Promise.withResolvers<void>();
  await page.route("**/roster-console.tsx*", async route => { await code.promise; await route.fallback(); });
  await page.goto(address());
  const find = page.getByLabel("Find", { exact: true });
  await find.pressSequentially("wor");
  code.resolve();
  await dom(page.locator("#people-title")).toBeVisible();
  await dom(page.getByRole("status").filter({ hasText: RECEIPT })).toBeVisible();
  await page.evaluate(async () => { for (let frames = 0; frames < 6; frames += 1) await new Promise(requestAnimationFrame); });
  await page.keyboard.type("d");
  await dom(find).toHaveValue("word");
});

test("nothing outside the list and its bar moves while people are ticked, and the bar downloads the ticked ones", async () => {
  const people = Array.from({ length: 12 }, (_, i) => ({ id: String(i), name: `Person ${i}`, employee_number: `E-${i}`, status: "ACTIVE" }));
  const answers: Record<string, unknown> = {
    "/api/v1/me/authz": { capabilities: [{ feature: "excel_download", permission: "allow", branch_scope: { kind: "all" }, org_wide: true, scoped: false }] },
    "/api/v1/employees": { total: 12, next_cursor: null, items: people },
    "/api/v1/employees/facets": { total: 12, status: [{ value: "ACTIVE", count: 12 }], employment_type: [], review: {} },
  };
  await page.route("**/api/v1/**", route => {
    const json = answers[new URL(route.request().url()).pathname];
    return json ? route.fulfill({ json }) : route.fallback();
  });
  await page.goto(address());
  const download = page.getByRole("button", { name: t("roster.export"), exact: true }), bar = page.locator("[data-selection-bar]");
  await dom(download).toBeEnabled();
  const tick = (row: RegExp) => page.getByRole("grid").getByRole("row", { name: row }).locator("label", { has: page.getByRole("checkbox") }).click();
  /** Each control outside the list and its bar, with where it stands and how wide it is. */
  const controls = () => page.locator("main").evaluate(main => [...main.querySelectorAll("a, button, input")]
    .filter(el => el.checkVisibility() && !el.closest("[role=grid], [data-selection-bar]"))
    .map(el => { const { x, y, width } = el.getBoundingClientRect(); return `${el.getAttribute("aria-label") ?? el.textContent} ${x} ${y} ${width}`; }));
  const before = await controls();
  expect(before.some(control => control.startsWith(t("roster.export")))).toBe(true);
  for (const name of ["Person 3", "Person 4"]) {
    await tick(new RegExp(name));
    await dom(bar).toBeVisible();
    expect(await controls(), `${name} ticked`).toEqual(before);
  }
  // Ten more: the count grows a digit.
  for (const { name } of people.filter((_, i) => i !== 3 && i !== 4)) await tick(new RegExp(`${name}\\b`));
  expect(await controls(), "everybody ticked").toEqual(before);
  await bar.getByRole("button", { name: t("uiLongTable.selection.clear") }).click();
  expect(await controls(), "nobody ticked").toEqual(before);

  await tick(/Person 5/);
  const dialog = page.getByRole("dialog", { name: t("roster.export.title") });
  await bar.getByRole("button", { name: t("roster.export"), exact: true }).click();
  await dom(dialog.getByRole("button", { name: t("roster.export.ticked", { count: 1 }), exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await dom(dialog).toBeHidden();
  // The head's own download stands for the list as filtered, whoever is ticked.
  await download.first().click();
  await dom(dialog.getByRole("button", { name: t("roster.export.commit", { count: 12 }), exact: true })).toBeVisible();
  await dom(dialog.getByText(t("roster.export.whom"))).toHaveCount(0);
}, 30_000);

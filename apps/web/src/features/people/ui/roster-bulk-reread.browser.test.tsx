// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { expect as dom, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps } from "../../../lib/browser-test";

let server: ViteDevServer, browser: Browser, page: Page;
const TOTAL = 600;
const personAt = (i: number) => ({ id: `00000000-0000-4000-8000-${String(i).padStart(12, "0")}`, name: `Person ${i}` });
const everyone = (count: number) => ({ json: { items: Array.from({ length: count }, (_, i) => personAt(i)), next_cursor: null, total: count } });
// How the next read of the filter answers, and how many reads have been made since the page loaded.
let answer: () => Promise<{ status?: number; json: unknown }>, reads = 0;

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
        import { createElement as h, useState } from 'react'; import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
        import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
        import { configure } from '@console/api'; import { loadCatalog } from '@console/i18n';
        import { RosterBulk } from '/apps/web/src/features/people/ui/roster-bulk';
        import { STALE_TIME_MS } from '/apps/web/src/lib/freshness';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        configure({ baseUrl:location.origin, refresh:{kind:'cookie'}, passkeys:{get:async()=>null,create:async()=>null} });
        const client = new QueryClient({ defaultOptions:{queries:{retry:false, refetchOnWindowFocus:false, staleTime:STALE_TIME_MS}} });
        // Every shown read is read again, as after a live change.
        window.rereadFilter = () => client.invalidateQueries();
        const everyone = { kind:'all', excluded:new Set() };
        const root = createRootRoute();
        // window.remount: the selection bar mounts afresh, as when a selection empties and is made again.
        function Bar() {
          const [mount, setMount] = useState(0);
          window.remount = () => setMount(n => n + 1);
          // window.rerender: the page renders again (a read landing, a live change) with nothing new for the bar.
          const [, setTick] = useState(0);
          window.rerender = () => setTick(n => n + 1);
          return h('main',null,h(RosterBulk,{ key:mount, sel:everyone, rows:[], total:${TOTAL}, query:{}, onClear:()=>{} }));
        }
        const people = createRoute({ getParentRoute:()=>root, path:'people', component:Bar });
        // The grid's route takes a moment to load, as a served route does, so the page renders while the move is pending.
        const grid = createRoute({ getParentRoute:()=>root, path:'people/grid', loader:()=>new Promise(done => setTimeout(done, 600)),
          component:()=>h('main',null,'bulk grid workspace') });
        const router = createRouter({ routeTree:root.addChildren([people, grid]), history:createMemoryHistory({ initialEntries:['/people'] }) });
        // Every navigation the page starts, so a test can count the moves one press makes.
        window.navigations = 0;
        router.subscribe('onBeforeNavigate', () => { window.navigations++; });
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
  // A tenant in setup, and a reader holding employee_directory_manage over the whole tenant.
  await page.route("**/api/v1/onboarding/checklist", route => route.fulfill({ json: { phase: "SETUP", steps: [], done: 0, total: 0 } }));
  await page.route("**/api/v1/access/me", route => route.fulfill({ json: { is_ops: false, entries: [{ grant_id: "g", role_name_ko: "held", domain: "hr_basic", level: "edit", enforcement: "ENFORCED", scope: { kind: "TENANT" } }] } }));
  await page.route("**/api/v1/employees?**", async route => {
    reads++;
    await route.fulfill(await answer());
  });
}, 60_000);
const open = async () => {
  reads = 0;
  await page.goto(`${server.resolvedUrls!.local[0]!}roster-bulk-reread-test?run`);
};
const cancelButton = () => page.getByRole("button", { name: t("crud.bulkCancel.open", { count: TOTAL }), exact: true });
const sheetOf = (count: number) => page.getByRole("dialog", { name: t("crud.bulkCancel.title", { count }), exact: true });
afterAll(async () => { await browser?.close(); await server?.close(); });

// A select-all's sheet keeps the people it opened with: a later re-read of the filter (a focus, another tab's change) must
// not close the open sheet and drop what was in it.
test("an open bulk cancel sheet stays open while the filter is read again", async () => {
  let release = () => {};
  answer = async () => everyone(TOTAL);
  await open();
  await cancelButton().click();
  const sheet = sheetOf(TOTAL);
  await dom(sheet).toBeVisible();
  // The re-read is held until the sheet has been checked while it runs.
  answer = () => new Promise(done => (release = () => done(everyone(TOTAL + 5))));
  await page.evaluate(() => void (window as unknown as { rereadFilter: () => Promise<void> }).rereadFilter());
  await expect.poll(() => reads).toBe(2);
  expect(await sheet.isVisible()).toBe(true);
  const landed = page.waitForResponse(response => response.url().includes("/api/v1/employees?"));
  release();
  await landed;
  await page.waitForTimeout(300);
  expect(await sheet.isVisible()).toBe(true);
  expect(await sheetOf(TOTAL + 5).count()).toBe(0);
}, 60_000);

// Each open reads the filter afresh: neither a list cached by an earlier open nor one kept after a failed re-read becomes
// the people a sheet cancels.
test("a select-all opened again uses only a read made for that open", async () => {
  answer = async () => everyone(TOTAL);
  await open();
  await cancelButton().click();
  await dom(sheetOf(TOTAL)).toBeVisible();
  await page.keyboard.press("Escape");
  await dom(sheetOf(TOTAL)).toBeHidden();
  // Within the read's fresh time the filter has grown: the next open shows the grown list, not the cached one.
  answer = async () => everyone(TOTAL + 5);
  await cancelButton().click();
  await dom(sheetOf(TOTAL + 5)).toBeVisible();
  await page.keyboard.press("Escape");
  await dom(sheetOf(TOTAL + 5)).toBeHidden();
  // The selection bar mounts afresh and the filter has grown again: the next open reads it, not the earlier mount's list.
  answer = async () => everyone(TOTAL + 7);
  await page.evaluate(() => (window as unknown as { remount: () => void }).remount());
  await cancelButton().click();
  await dom(sheetOf(TOTAL + 7)).toBeVisible();
  await page.keyboard.press("Escape");
  await dom(sheetOf(TOTAL + 7)).toBeHidden();
  // The next read fails: no sheet opens on the list read before it.
  answer = async () => ({ status: 500, json: { code: "internal", message: "failed" } });
  const before = reads;
  await page.getByRole("button", { name: t("crud.bulkCancel.open", { count: TOTAL }), exact: true }).click();
  await expect.poll(() => reads).toBeGreaterThan(before);
  await page.waitForTimeout(300);
  expect(await page.getByRole("dialog").count()).toBe(0);
}, 60_000);

// The bar's other buttons keep their words while a select-all is read for the one pressed: a label that changed back
// when the read landed would move every button after it, the clear-selection button included, long after the press.
test("pressing one bulk command leaves the other buttons' words as they were while the filter is read", async () => {
  let release = () => {};
  answer = () => new Promise(done => (release = () => done(everyone(TOTAL))));
  await open();
  const assign = page.getByRole("button", { name: t("people.bulk.open", { count: TOTAL }), exact: true });
  await dom(assign).toBeVisible();
  await cancelButton().click();
  await expect.poll(() => reads).toBe(1);
  await dom(assign).toBeVisible();
  release();
  await dom(sheetOf(TOTAL)).toBeVisible();
  await page.keyboard.press("Escape");
  await dom(sheetOf(TOTAL)).toBeHidden();
}, 60_000);

// Its own press reads the select-all before the workspace opens: its busy words stay until the bar goes with the
// move, so they never come back late and move what follows them.
test("the bulk assignment button keeps its busy words until its select-all moves to the workspace", async () => {
  let release = () => {};
  answer = () => new Promise(done => (release = () => done(everyone(TOTAL))));
  await open();
  const navigations = () => page.evaluate(() => (window as unknown as { navigations: number }).navigations);
  const assign = page.getByRole("button", { name: t("people.bulk.open", { count: TOTAL }), exact: true });
  await dom(assign).toBeVisible();
  const before = await navigations();
  await assign.click();
  const busy = page.getByRole("button", { name: t("roster.bulk.resolving"), exact: true });
  await dom(busy).toBeVisible();
  release();
  await expect.poll(navigations).toBe(before + 1);
  await dom(busy).toBeVisible();
}, 60_000);

// A select-all opens the bulk grid with one move per open. The workspace used to be opened from an effect that ran on
// every render, so each render while the move was pending started the move again.
test("a select-all opens the bulk grid with one navigation", async () => {
  answer = async () => everyone(TOTAL);
  await open();
  const navigations = () => page.evaluate(() => (window as unknown as { navigations: number }).navigations);
  const grid = page.getByRole("button", { name: t("bulkGrid.open", { count: TOTAL }), exact: true });
  await dom(grid).toBeVisible();
  const before = await navigations();
  await grid.click();
  // The page renders a few times while the move is pending; none of those renders may start the move again.
  for (let i = 0; i < 3; i++) {
    await page.waitForTimeout(100);
    await page.evaluate(() => (window as unknown as { rerender: () => void }).rerender());
  }
  await dom(page.getByText("bulk grid workspace", { exact: true })).toBeVisible();
  await page.waitForTimeout(300);
  expect(await navigations() - before).toBe(1);
}, 60_000);

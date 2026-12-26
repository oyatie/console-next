// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { expect as dom, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, settleFonts } from "../../../lib/browser-test";

const CODE = ["appointments-content", "bulk-console"].map(name => `/apps/web/src/features/people/ui/${name}.tsx`);
const saved = { name: "Hong Gildong", number: "E-9" };
let server: ViteDevServer, browser: Browser, pages: Page[], page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/appointments-opening-test", logLevel: "error",
    define: { "process.env.VIRT_ON": "true" }, optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "appointments-opening-test",
      resolveId: id => id === "/appointments-opening-test.js" ? "\0appointments-opening-test" : undefined,
      // The people page in the frame's main, under a person registered a moment ago.
      load: id => id === "\0appointments-opening-test" ? `
        import { createElement as h } from 'react'; import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
        import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
        import { configure } from '@console/api'; import { loadCatalog } from '@console/i18n';
        import { PeopleRoute } from '/apps/web/src/features/people/ui/people-route';
        import { receipts } from '/apps/web/src/features/people/ui/use-register-receipts';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        configure({ baseUrl:location.origin, refresh:{kind:'cookie'}, passkeys:{get:async()=>null,create:async()=>null} });
        receipts.push({ id:'9', updatedAt:'', undoable:true, ...${JSON.stringify(saved)} });
        const need = { domain:'hr_basic', level:'edit' };
        const root = createRootRoute(), app = createRoute({ getParentRoute:()=>root, id:'app' });
        const people = createRoute({ getParentRoute:()=>app, path:'people', validateSearch:search=>search, component:PeopleRoute,
          beforeLoad:async()=>{ await window.checking; return { peopleAccess:{ roster:need, team:need, appointments:need, notices:need, exits:need, unplaced:need } }; } });
        const router = createRouter({ routeTree:root.addChildren([app.addChildren([people])]), history:createMemoryHistory({ initialEntries:['/people'] }) });
        window.router = router;
        createRoot(document.getElementById('root')).render(h('div',{ style:{ position:'fixed', inset:0, display:'grid', gridTemplateRows:'72px minmax(0, 1fr) 24px' } }, h('header'),
          h('main',{ id:'main', style:{ display:'flex', flexDirection:'column', minHeight:0, overflow:'auto' } },
            h(QueryClientProvider,{ client:new QueryClient({ defaultOptions:{ queries:{ retry:false } } }) }, h(RouterProvider,{ router }))), h('footer')));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url !== "/appointments-opening-test") return next();
        res.setHeader("Content-Type", "text/html");
        res.end('<html lang="ko"><title>People</title><div id="root"></div><script type="module" src="/appointments-opening-test.js"></script></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  // A context per test: a page keeps the code it has read, and the second test wants it late. Each page is compiled and
  // loaded here, up to the roster that asks for the composer's code only with the first person ticked.
  pages = [await open(), await open(), await open()];
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

/** What the composer's own reads wait for; the roster's are answered at once. */
let read: Promise<unknown>;
beforeEach(() => {
  read = Promise.resolve();
  page = pages.shift()!;
});

async function open() {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 } });
  const page = await context.newPage();
  await page.route("**/api/v1/**", async route => {
    const url = new URL(route.request().url());
    if (url.pathname === "/api/v1/reason-codes") await read;
    const people = Array.from({ length: 3 }, (_, i) => ({ id: String(i), name: `Person ${i}`, employee_number: `E-${i}`, status: "ACTIVE", hire_date: "2025-01-01", employment_type: "REGULAR" }));
    await route.fulfill({ json: url.pathname === "/api/v1/access/me" ? { is_ops: true, entries: [], decisions: { bulk_appointment: true } } : url.pathname === "/api/v1/org-structure" ? { entities: [] }
      // Every server sends this one. Without it the page, in a development build, drew itself anew without end.
      : url.pathname === "/api/v1/settings" ? { items: [{ key: "hr.contract_soon_days", value: 60 }] }
      : url.pathname === "/api/v1/employees" ? { total: 3, next_cursor: null, items: people } : { items: [] } });
  });
  await page.goto(`${server.resolvedUrls!.local[0]}appointments-opening-test`);
  await page.locator('[role="row"][data-row-id]').nth(2).waitFor();
  return page;
}

/** Three people ticked, and every frame from the press on: what stands in the dock, the commit bar and the step line. */
async function pick() {
  const receipt = page.getByRole("status").filter({ hasText: t("register.saved", saved) });
  await dom(receipt).toBeVisible();
  const rows = page.locator('[role="row"][data-row-id]');
  await dom(rows).toHaveCount(3);
  for (const i of [0, 1, 2]) await rows.nth(i).locator("label", { has: page.getByRole("checkbox") }).click();
  await settleFonts(page);
  await page.evaluate(() => {
    const at = (selector: string) => { const b = document.querySelector(selector)?.getBoundingClientRect(); return b?.height ? `${b.x},${b.y} ${b.width}x${b.height}` : ""; };
    const frames: Frame[] = [];
    Object.assign(window, { frames });
    addEventListener("click", () => {
      const next = () => { frames.push({ dock: at("[data-status-dock] > *"), bar: at("[data-sticky]"), steps: at("ol[aria-label]"), titles: [...document.querySelectorAll("main :is(h1, h2)")].map(title => title.textContent), roster: !!at("[data-row-id]") }); requestAnimationFrame(next); };
      requestAnimationFrame(next);
    }, { capture: true, once: true });
  });
  return {
    receipt,
    rest: await page.locator("[data-status-dock] > *").first().evaluate(el => { const b = el.getBoundingClientRect(); return `${b.x},${b.y} ${b.width}x${b.height}`; }),
    press: () => page.getByRole("button", { name: t("people.bulk.open", { count: 3 }), exact: true }).click(),
    /** The frames once the composer has read its people. */
    frames: async () => {
      await dom(page.getByRole("group", { name: t("bulk.page.kind"), exact: true }).getByRole("button").first()).toBeEnabled();
      return page.evaluate(() => (window as unknown as { frames: Frame[] }).frames);
    },
  };
}
type Frame = { dock: string; bar: string; steps: string; titles: string[]; roster: boolean };

// A `lazy` composer showed its placeholder for 300 ms with its code already there, and only then its bar; the step line
// above it was squeezed to half its height until the people were read.
test("the bulk composer stands with its commit bar and its steps in the frame that leaves the roster", async () => {
  let land!: (_?: unknown) => void;
  read = new Promise(done => { land = done; });
  const { press, frames } = await pick();
  await page.evaluate(`Promise.all(${JSON.stringify(CODE)}.map(code => import(code)))`);
  await press();
  await dom(page.locator("[data-sticky]")).toBeVisible();
  await page.waitForTimeout(100);
  land();
  const after = (await frames()).filter(frame => !frame.roster);
  expect(after[0]!.bar).not.toBe("");
  expect([...new Set(after.map(frame => frame.bar))]).toEqual([after[0]!.bar]);
  expect([...new Set(after.map(frame => frame.steps))]).toEqual([after[0]!.steps]);
  // The people picked are counted before they are read, so the title does not say none first.
  expect(after.filter(frame => !frame.titles.includes(t("bulk.page.titleNone", { n: 3 })))).toEqual([]);
});

// The composer's bar comes where the receipt of the last registration stands. On a slow line it lifted the receipt a
// third of a second after the press, from under a press on its way to it.
test("with the composer's code late, the last receipt gives way with the press and is back with the roster", async () => {
  let pressed!: (_?: unknown) => void;
  const late = new Promise(done => { pressed = done; }).then(() => new Promise(done => setTimeout(done, 350)));
  const asked: string[] = [];
  await page.route(url => CODE.includes(url.pathname), async route => { asked.push(new URL(route.request().url()).pathname); await late; await route.fallback(); });
  const { receipt, rest, press, frames } = await pick();
  await press();
  pressed();
  const seen = await frames();
  expect(asked, "the code asked for after the page had loaded").toContain(CODE[0]);
  expect([...new Set(seen.filter(frame => frame.roster).map(frame => frame.dock))].filter(at => at !== rest)).toEqual([]);
  expect(seen.filter(frame => !frame.roster && frame.dock)).toEqual([]);
  await page.evaluate(() => (window as unknown as { router: { navigate: (to: object) => Promise<void> } }).router.navigate({ to: "/people", search: {} }));
  await dom(receipt.getByRole("button", { name: t("uiReceipt.undoApplied") })).toBeVisible();
});

// The tab changes with the press; the route's own checks can still be on their way.
test("the last receipt gives way with the press, not once the route has been checked", async () => {
  const { press, frames } = await pick();
  await page.evaluate(() => { Object.assign(window, { checking: new Promise(() => {}) }); });
  await press();
  expect((await frames()).filter(frame => !frame.roster && frame.dock)).toEqual([]);
});

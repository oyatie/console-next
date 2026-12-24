// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, expect, test } from "vitest";
import { createServer, type ViteDevServer } from "vite";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage, type Browser, type Page } from "../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  server = await createServer({
    configFile: false, cacheDir: ".cache/org-tabs-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "org-tabs-test",
      configureServer(vite) {
        vite.middlewares.use((req, res, next) => {
          if (!req.url?.startsWith("/org-tabs-test?")) return next();
          res.setHeader("Content-Type", "text/html");
          res.end('<!doctype html><html lang="ko"><title>Org</title><div id="root"></div><script type="module" src="/org-tabs-test.js"></script></html>');
        });
      },
      resolveId: id => id === "/org-tabs-test.js" ? "\0org-tabs-test" : undefined,
      // An org tab's list head: its title read, not drawn (the tab names the list), and a tool that lands with a later read.
      load: id => id === "\0org-tabs-test" ? `
        import React from 'react';
        import { createRoot } from 'react-dom/client';
        import { PageHead } from '/apps/web/src/ui/page-head/page-head.tsx';
        import { PageHeadingLevel } from '/apps/web/src/ui/page/page-scope.ts';
        import s from '/apps/web/src/routes/org-tabs.module.css';
        import { PageTabs } from '/apps/web/src/ui/tabs/page-tabs.tsx';
        import { TabNav } from '/apps/web/src/ui/tabs/tabs.tsx';
        import { tabClass } from '/apps/web/src/ui/tabs/tab-class.ts';
        import '/apps/web/src/app.css';
        const h = React.createElement;
        function Head() {
          const [tool, setTool] = React.useState(false);
          React.useEffect(() => { window.landTool = () => setTool(true); }, []);
          return h('div', { className: s.consoleFrame }, h('div', { 'data-pattern': 'list-record' },
            h(PageHeadingLevel.Provider, { value: 2 }, h(PageHead, { band: true, title: 'Entities', tools: tool ? h('span', { className: 'chip chip--info' }, 'Setup') : undefined,
              asOf: h('section', { 'data-as-of': '' }, h('button', { className: 'btn btn--chip' }, 'As of today')) }))));
        }
        // The change list: the page's title and views, and under them the lanes with the list's title read, not drawn.
        const Lanes = () => h('div', { className: s.consoleFrame },
          h(PageHead, { band: true, title: 'Organization', filters: h(PageTabs, { label: 'Views', items: [{ id: 'chart', label: 'Chart' }, { id: 'changes', label: 'Changes' }], selected: 'changes', onSelect() {}, href: id => '#' + id }) }),
          h('div', { 'data-pattern': 'list-record' }, h(PageHeadingLevel.Provider, { value: 2 }, h(PageHead, { band: true, title: 'Changes', filters: h(TabNav, { label: 'Lanes', overflow: 'scroll' }, h('a', { href: '#open', className: tabClass }, h('span', null, 'Open'))) }))));
        createRoot(document.getElementById('root')).render(h(location.search.includes('lanes') ? Lanes : Head));
      ` : undefined }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("an org tab's list head keeps its height when a tool lands in its row, with its title read and not drawn", async () => {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}org-tabs-test?head=list`, page.locator("[data-as-of]"));
  const asOf = () => page.evaluate(() => document.querySelector("[data-as-of]")!.getBoundingClientRect().top);
  const before = await asOf();
  await page.evaluate(() => (window as unknown as { landTool: () => void }).landTool());
  await page.getByText("Setup", { exact: true }).waitFor();
  expect(await asOf()).toBe(before);
  // The title is still the head's heading for a screen reader.
  expect(await page.getByRole("heading", { level: 2, name: "Entities" }).count()).toBe(1);
}, 60_000);

test("the change list's lanes start under the page's title, and a phone holds no empty line above them", async () => {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}org-tabs-test?head=lanes`, page.getByRole("navigation", { name: "Lanes" }));
  const box = (el: ReturnType<Page["getByText"]>) => el.evaluate(x => { const { left, top, height } = x.getBoundingClientRect(); return { left, middle: top + height / 2, top }; });
  const title = await box(page.getByRole("heading", { level: 1, name: "Organization" }));
  const views = await box(page.getByRole("link", { name: "Changes" }));
  expect(Math.abs(views.middle - title.middle), "the views stand level with the title").toBeLessThanOrEqual(1);
  expect((await box(page.getByText("Open", { exact: true }))).left).toBe(title.left);
  await page.setViewportSize({ width: 390, height: 844 });
  const lanes = await box(page.getByRole("navigation", { name: "Lanes" }));
  const band = await box(page.locator('[data-pattern="list-record"] header'));
  expect(lanes.top - band.top).toBeLessThan(16);
  await page.setViewportSize({ width: 1280, height: 720 });
}, 60_000);

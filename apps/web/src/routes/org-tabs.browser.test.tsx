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
        import '/apps/web/src/app.css';
        const h = React.createElement;
        function Head() {
          const [tool, setTool] = React.useState(false);
          React.useEffect(() => { window.landTool = () => setTool(true); }, []);
          return h('div', { className: s.consoleFrame }, h('div', { 'data-pattern': 'list-record' },
            h(PageHeadingLevel.Provider, { value: 2 }, h(PageHead, { band: true, title: 'Entities', tools: tool ? h('span', { className: 'chip chip--info' }, 'Setup') : undefined,
              asOf: h('section', { 'data-as-of': '' }, h('button', { className: 'btn btn--chip' }, 'As of today')) }))));
        }
        createRoot(document.getElementById('root')).render(h(Head));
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

// SPDX-License-Identifier: LicenseRef-Proprietary
import { dirname, resolve } from "node:path";
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, expect, test } from "vitest";
import { createServer, searchForWorkspaceRoot, type ViteDevServer } from "vite";
import { browserEngine, browserTestOptimizeDeps, type Browser, type Page } from "../browser-test";

// The refusal's access request opens with the press, at its full size: a form that waited for its code after the press
// grew under the reader and pushed the reason disclosure and the support reference below it down the page.
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  server = await createServer({
    configFile: false, appType: "custom", cacheDir: ".cache/vite-denied-request-test",
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { alias: { "@console/api": resolve("packages/api/src"), "@console/i18n": resolve("packages/i18n/src") }, dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [searchForWorkspaceRoot(process.cwd()), dirname(realpathSync(resolve("node_modules/pretendard")))] } },
    plugins: [{
      name: "denied-request-test",
      configureServer(s) {
        s.middlewares.use((req, res, next) => {
          if (req.url !== "/denied-request-fixture") return next();
          res.setHeader("Content-Type", "text/html; charset=utf-8");
          res.end('<!doctype html><html lang="ko"><head><title>Access request</title></head><body><div id="root"></div><script type="module" src="/__denied-request-test.tsx"></script></body></html>');
        });
      },
      resolveId: id => id === "/__denied-request-test.tsx" ? id : undefined,
      load: id => id === "/__denied-request-test.tsx" ? `import React from "react";
      import { createRoot } from "react-dom/client";
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog } from '@console/i18n';
      import { RequestAccess } from '/apps/web/src/lib/react/denied-request.tsx';
      await loadCatalog('ko');
      const h = React.createElement;
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h('main', null, h(RequestAccess, { screen: '/people/exits' }))));
` : undefined,
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  await page.goto(`${server.resolvedUrls!.local[0]}denied-request-fixture`);
  await page.locator("main button").waitFor();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("the access request form is drawn in the press's own commit once the refusal has shown", async () => {
  // The refusal stays on screen while the reader reads it; by the press, the form's code is in.
  await page.waitForLoadState("networkidle");
  const drawn = await page.evaluate(async () => {
    document.querySelector<HTMLButtonElement>("main button")!.click();
    // React commits the press in a microtask it queued during the click; this one runs after it, before any frame.
    await new Promise<void>((done) => queueMicrotask(done));
    return Boolean(document.querySelector("main form"));
  });
  expect(drawn).toBe(true);
});

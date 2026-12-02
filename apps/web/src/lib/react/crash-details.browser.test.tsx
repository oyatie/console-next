// SPDX-License-Identifier: LicenseRef-Proprietary
import { dirname, resolve } from "node:path";
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, test } from "vitest";
import { expect } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, openBrowserTestPage, type Browser, type Page } from "../browser-test";
import { loadCatalog, t } from "@console/i18n";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/crash-details-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), dirname(realpathSync("node_modules/pretendard"))] } },
    plugins: [{ name: "crash-details-test", resolveId: id => id === "/crash-details-test.js" ? "\0crash-details-test" : undefined,
      load: id => id === "\0crash-details-test" ? `
        import React from 'react'; import {createRoot} from 'react-dom/client';
        import {loadCatalog} from '@console/i18n';
        import {CrashDetails} from '/apps/web/src/lib/react/crash-details.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        document.documentElement.dataset.experience = "console";
        // The crash's support reference answers only when the test says so.
        let answer; const reference = new Promise(resolve => { answer = resolve; });
        window.answerReference = () => answer({ support_ref: "0123456789abcdef", support_ref_at: "2026-12-01T00:00:00Z" });
        globalThis.consoleErrorBeacon = { reference: () => reference };
        createRoot(document.getElementById('root')).render(React.createElement('main', null, React.createElement(CrashDetails, { error: new Error('boom') })));
      ` : undefined }],
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  await page.route(/\/crash-details-test(?:\?.*)?$/, route => route.fulfill({ contentType: "text/html", body: '<html lang="ko"><title>Crash</title><div id="root"></div><script type="module" src="/crash-details-test.js"></script></html>' }));
}, 60_000);
afterAll(async () => { await page?.close(); await browser?.close(); await server?.close(); });

test("a support reference that lands after the status link never moves it", async () => {
  const status = page.getByRole("link", { name: t("live.statusPage") });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}crash-details-test`, status);
  const before = await status.boundingBox();
  await page.evaluate(() => (window as unknown as { answerReference(): void }).answerReference());
  await expect(page.locator("[data-support-reference]")).toBeVisible();
  expect(await status.boundingBox()).toEqual(before);
}, 60_000);

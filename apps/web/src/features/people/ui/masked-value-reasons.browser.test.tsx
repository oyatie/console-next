// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  server = await createServer({ configFile: false, cacheDir: ".cache/privacy-reasons-test", logLevel: "error", optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "privacy-reasons-test", resolveId: (id) => id === "/privacy-reasons-test.js" ? "\0privacy-reasons-test" : undefined,
      load: (id) => id === "\0privacy-reasons-test" ? `
        import {createElement} from 'react'; import {createRoot} from 'react-dom/client';
        import {QueryClient,QueryClientProvider} from '@tanstack/react-query'; import {configure} from '@console/api';
        import {loadCatalog} from '@console/i18n'; import {RrnValue} from '/apps/web/src/features/people/ui/rrn-value.tsx';
        import '/apps/web/src/app.css';
        configure({baseUrl:location.origin,refresh:{kind:'cookie'},passkeys:{get:async()=>({id:"proof"}),create:async()=>null}});
        await loadCatalog('ko');
        createRoot(document.getElementById('root')).render(createElement(QueryClientProvider,{client:new QueryClient({defaultOptions:{queries:{retry:false}}})},
          createElement(RrnValue,{employeeId:'person',who:'한기록',masked:'••••••-•••••••'})));
      ` : undefined,
      configureServer: (vite) => { vite.middlewares.use((req, res, next) => {
        if (req.url?.split("?")[0] !== "/privacy-reasons-test") return next();
        res.setHeader("Content-Type", "text/html"); res.end('<!doctype html><html lang="ko"><head><title>개인정보</title></head><body><div id="root"></div><script type="module" src="/privacy-reasons-test.js"></script></body></html>');
      }); },
    }],
  });
  await server.listen(); browser = await chromium.launch(); page = await (await browser.newContext()).newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// Opened before its reason codes answer, the reveal drew its two buttons under an empty list; the chips then pushed them down.
test("the reasons and the actions draw together, so codes answering after the open move no button", async () => {
  const held = Promise.withResolvers<void>();
  await page.route("**/api/v1/reason-codes?**", async (route) => {
    await held.promise;
    await route.fulfill({ json: { items: [{ code: "REVIEW", system: false, label_ko: "업무 확인", active: true, requires_note: false }] } });
  });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}privacy-reasons-test`, page.getByRole("button", { name: /주민등록번호 보기/ }));
  await page.getByRole("button", { name: /주민등록번호 보기/ }).click();
  const dialog = page.getByRole("dialog");
  await dialog.waitFor();
  expect(await dialog.getByRole("button", { name: "보기", exact: true }).count()).toBe(0);
  held.resolve();
  await dialog.getByText("업무 확인", { exact: true }).waitFor();
  expect(await dialog.getByRole("button", { name: "보기", exact: true }).isDisabled()).toBe(true);
});

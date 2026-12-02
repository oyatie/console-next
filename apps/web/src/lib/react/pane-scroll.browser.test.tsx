// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, openBrowserTestPage, type Browser, type Page } from "../browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./pane-scroll.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  server = await createServer({ configFile: false, cacheDir: ".cache/pane-scroll-test", logLevel: "error",
    optimizeDeps: { ...browserTestOptimizeDeps, entries: ["apps/web/src/lib/react/pane-scroll.browser-fixture.tsx"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.route(url => url.pathname.endsWith("/pane-scroll-test"), route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Pane scroll</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const frames = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));

test("a record opened from the URL starts at its top, while the record shown keeps its place", async () => {
  const pane = (id: string) => page.getByRole("complementary", { name: `Record ${id}`, exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}pane-scroll-test?sel=a`, pane("a"));
  const body = page.locator('[data-pane="record"] [tabindex="0"]').last();
  const top = () => body.evaluate(el => el.scrollTop);
  await body.evaluate(el => { el.scrollTop = 2000; });
  await frames();
  // The same record drawn again, or kept through a navigation, stays where its reader left it.
  await page.getByRole("button", { name: "Render", exact: true }).click();
  await page.getByRole("button", { name: "Note", exact: true }).click();
  await element(page).toHaveURL(/note=1/);
  await frames();
  expect(await top()).toBe(2000);
  // Another record never inherits that place, from the page or from the router's restore: drawn part-way down,
  // its controls move under the pointer as its reads land.
  await page.getByRole("button", { name: "Row b", exact: true }).click();
  await element(pane("b")).toBeVisible();
  await frames();
  expect(await top()).toBe(0);
});

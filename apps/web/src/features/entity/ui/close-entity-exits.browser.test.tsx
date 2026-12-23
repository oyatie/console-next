// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./close-entity-exits.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
let release = () => {};
beforeAll(async () => {
  server = await createServer({ configFile: false, cacheDir: ".cache/close-entity-exits-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  await page.route("**/close-entity-exits-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="en"><title>Entity exits</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  const people = [{ id: "00000000-0000-4000-8000-000000000001", name: "Person 1" }, { id: "00000000-0000-4000-8000-000000000002", name: "Person 2" }];
  // The people read answers only when the test lets it, as a large entity's pages take a while.
  await page.route("**/api/v1/employees?**", async route => {
    await new Promise<void>(done => { release = done; });
    await route.fulfill({ json: { items: people, total: 2, next_cursor: null, roster_stamp: "a".repeat(64) } });
  });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("a last day and reason chosen before the people read lands open the exits once it lands", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}close-entity-exits-test`);
  const day = page.getByRole("textbox", { name: /^Last working day/ });
  await day.fill("2027-01-29");
  await day.blur();
  await page.getByText("Business closure", { exact: true }).click();
  await element(page.getByRole("radio", { name: "Business closure" })).toBeChecked();
  release();
  await element(page.getByRole("button", { name: "Open exits for 2 employees", exact: true })).toBeEnabled();
}, 60_000);

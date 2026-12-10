// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { browserTestOptimizeDeps, chromium, openBrowserTestPage, type Browser, type Page, platformFromAddress } from "../../lib/browser-test";
import { SINGLE_KEYS_KEY } from "../../lib/prefs";

const [fixture] = Object.values(import.meta.glob<string>("./action-grid.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  server = await createServer({ configFile: false, cacheDir: ".cache/action-grid-test", logLevel: "error",
    optimizeDeps: { ...browserTestOptimizeDeps, entries: ["apps/web/src/ui/action-grid/action-grid.browser-fixture.tsx"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd()] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  await platformFromAddress(page);
  await page.route("**/action-grid-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="en"><title>Action grid</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
}, 120_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("with single keys off the grid's letters wait and show no hint while ⌘X, Enter and Escape still act; back on, a letter picks with no reload", async () => {
  const grid = page.getByRole("dialog", { name: "Acts" });
  const picked = page.getByRole("status", { name: "Picked" });
  const hints = grid.locator("kbd");
  const open = () => openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}action-grid-test?platform=MacIntel`, grid);
  await open();
  await element(hints).toHaveText(["M", "⌘X"]);
  await page.evaluate(key => localStorage.setItem(key, "off"), SINGLE_KEYS_KEY);
  // The grid reads the setting when it draws: a letter that waits has no hint, the chord keeps its own.
  await open();
  await element(hints).toHaveText(["⌘X"]);
  // The letters are pressed first: had one picked, its act would stand before the chord's.
  await page.keyboard.press("m");
  await page.keyboard.press("Shift+M");
  await page.keyboard.press("Meta+x");
  await element(picked).toHaveText("exit");
  // The grid focuses its first act when it opens; Enter on it is a press of that button.
  await page.keyboard.press("Enter");
  await element(picked).toHaveText("exit move");

  await page.evaluate(key => localStorage.removeItem(key), SINGLE_KEYS_KEY);
  await page.keyboard.press("m");
  await element(picked).toHaveText("exit move move");
  await element(hints).toHaveText(["M", "⌘X"]);

  await page.evaluate(key => localStorage.setItem(key, "off"), SINGLE_KEYS_KEY);
  await page.keyboard.press("Escape");
  await element(grid).toHaveCount(0);
}, 60_000);

// The chord takes Command or Control, as every Mod chord does; off Apple systems the cap names Ctrl and Control acts.
test("on Windows the grid's chord cap reads Ctrl+X, and Control+X picks its act", async () => {
  await page.evaluate(key => localStorage.removeItem(key), SINGLE_KEYS_KEY);
  const grid = page.getByRole("dialog", { name: "Acts" });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}action-grid-test?platform=Win32`, grid);
  await element(grid.locator("kbd")).toHaveText(["M", "Ctrl+X"]);
  await page.keyboard.press("Control+x");
  await element(page.getByRole("status", { name: "Picked" })).toHaveText("exit");
}, 60_000);

test("a grid drawn in a page the shell still holds takes no keys, clicks or focus until the page is shown, then focuses its first act", async () => {
  await page.evaluate(key => localStorage.removeItem(key), SINGLE_KEYS_KEY);
  // A fresh document: from the same page a new hash alone would not load the fixture again.
  await page.goto("about:blank");
  // Held, the grid is out of the accessibility tree: found by its markup.
  await page.goto(`${server.resolvedUrls!.local[0]}action-grid-test#held`, { waitUntil: "commit", timeout: 0 });
  await page.locator('[data-phase-pending] [role="dialog"]').waitFor({ state: "attached", timeout: 0 });
  await page.keyboard.press("Meta+x");
  await page.keyboard.press("Escape");
  await page.mouse.click(1, 1);
  await page.evaluate(() => window.dispatchEvent(new Event("settle")));
  const grid = page.getByRole("dialog", { name: "Acts" });
  await element(grid).toBeVisible();
  await element(grid.getByRole("button", { name: /^Move/ })).toBeFocused();
  // Had the held grid taken the chord, its act would stand before this one.
  await page.keyboard.press("Enter");
  await element(page.getByRole("status", { name: "Picked" })).toHaveText("move");
}, 60_000);

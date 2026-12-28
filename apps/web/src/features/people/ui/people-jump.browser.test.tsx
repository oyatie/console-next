// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { i18n, loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps, chromium, openBrowserTestPage, type Browser, type Page, platformFromAddress } from "../../../lib/browser-test";
import { SINGLE_KEYS_KEY } from "../../../lib/prefs";

const [fixture] = Object.values(import.meta.glob<string>("./people-jump.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
  server = await createServer({ configFile: false, cacheDir: ".cache/people-jump-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), realpathSync("node_modules/pretendard")] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  await platformFromAddress(page);
  await page.route("**/people-jump-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="en"><title>People keys</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
}, 120_000);
afterAll(async () => { i18n.set("ko"); await browser?.close(); await server?.close(); });

test("with single keys off ? waits and ⌘/ still opens the people key map, which lists that chord and says single keys are off", async () => {
  const map = page.getByRole("dialog", { name: t("peopleJump.keys"), exact: true });
  const off = map.getByText(t("account.singleKeys.off"), { exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}people-jump-test?platform=MacIntel`, page.getByText(t("people.title"), { exact: true }));

  await page.keyboard.press("Shift+Slash");
  await element(map).toBeVisible();
  await element(map.getByText("⌘/", { exact: true })).toBeVisible();
  await element(off).toHaveCount(0);
  await page.keyboard.press("Escape");
  await element(map).toHaveCount(0);

  // Read at each key and each draw: no reload.
  await page.evaluate(key => localStorage.setItem(key, "off"), SINGLE_KEYS_KEY);
  await page.keyboard.press("Shift+Slash");
  await element(map).toHaveCount(0);
  await page.keyboard.press("ControlOrMeta+Slash");
  await element(off).toBeVisible();
  // The line is longer than the hint it replaces: it wraps inside the panel's head, and the Esc chip beside it
  // keeps its label inside its border.
  const [panel, line] = [(await map.boundingBox())!, (await off.boundingBox())!];
  expect(line.x).toBeGreaterThanOrEqual(panel.x);
  expect(line.x + line.width).toBeLessThanOrEqual(panel.x + panel.width);
  expect(await map.locator("kbd", { hasText: "Esc" }).first().evaluate(chip => chip.scrollWidth <= chip.clientWidth)).toBe(true);
}, 60_000);

// Each chord takes Command or Control; the key map names the key this system's keyboard has.
test.each([{ platform: "Win32", mod: "Ctrl+" }, { platform: "MacIntel", mod: "⌘" }])("on $platform the people key map lists the find, help and undo chords with $mod", async ({ platform, mod }) => {
  await page.evaluate(key => localStorage.removeItem(key), SINGLE_KEYS_KEY);
  const map = page.getByRole("dialog", { name: t("peopleJump.keys"), exact: true });
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}people-jump-test?platform=${platform}`, page.getByText(t("people.title"), { exact: true }));
  await page.keyboard.press("Shift+Slash");
  for (const key of ["K", "/", "Z"]) await element(map.getByText(`${mod}${key}`, { exact: true })).toBeVisible();
  await element(map.getByText(/⌘|Ctrl/)).toHaveCount(3);
}, 60_000);

test("the search is fetched once the page stands, and a ⌘K pressed sooner opens it as soon as it is there", async () => {
  const held = Promise.withResolvers<void>();
  const file = /people-search\.tsx/;
  let asked = 0;
  await page.route(file, async route => { asked++; await held.promise; await route.continue(); });
  try {
    await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}people-jump-test?platform=MacIntel`, page.getByText(t("people.title"), { exact: true }));
    // Nobody has pressed anything yet: it comes by itself, and the page has not waited for it.
    await expect.poll(() => asked).toBe(1);
    await page.keyboard.press("ControlOrMeta+k");
    const search = page.getByRole("dialog", { name: t("peopleJump.label"), exact: true });
    expect(await search.count()).toBe(0);
    held.resolve();
    await element(search.getByRole("searchbox")).toBeFocused();
    await page.keyboard.type("Kim");
    await element(search.getByRole("searchbox")).toHaveValue("Kim");
    // Pressed again it starts empty, as before.
    await page.keyboard.press("ControlOrMeta+k");
    await element(search.getByRole("searchbox")).toHaveValue("");
  } finally { held.resolve(); await page.unroute(file); }
}, 60_000);

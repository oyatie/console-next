// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { createServer, type DepOptimizationOptions } from "vite";
import type { BrowserContext, Locator, Page } from "@playwright/test";
import { chromium, expect, firefox, webkit } from "@playwright/test";
import { e2eBrowser } from "../../../../e2e/browser";
export { chromium, type Browser, type BrowserContext, type Page } from "@playwright/test";

export const browserEngine = () => ({ chromium, firefox, webkit }[e2eBrowser()]);

// Virtual fixtures evade Vite's scanner, so every package the page can import is listed and prebundled before the browser loads React.
// Discovery stays off: a package found mid-file re-ran the optimizer, and with HMR off a page loading across that run got two Reacts.
// With discovery off Vite never reads `entries`, so every package must be in `include`; browser-test.test.ts names any that is missing.
export const browserTestOptimizeDeps: DepOptimizationOptions = {
  include: ["react", "react/jsx-runtime", "react/jsx-dev-runtime", "react-dom", "react-dom/client", "react-dom/server", "@tanstack/react-query", "@tanstack/react-router", "intl-messageformat", "lucide-react", "@internationalized/date", "openapi-fetch", "react-aria-components", "exceljs"],
  noDiscovery: true,
};

export async function openBrowserTestPage(page: Page, url: string, ready: Locator) {
  await page.goto(url, { waitUntil: "commit", timeout: 0 });
  await waitForBrowserTestPage(page, ready);
}

export async function waitForBrowserTestPage(page: Page, ready: Locator) {
  // The enclosing Vitest hook/test owns the budget; unrelated resources are not a render signal.
  await ready.waitFor({ timeout: 0 });
  await settleFonts(page);
}

/**
 * Drops every route so the next test can add its own; an answer still under way is left to end unheard. One route that
 * answers nothing stays: when an answer ends with no route left, Playwright stops intercepting without waiting for it,
 * which can land after the next test's routes, and that test's page asks the real server.
 */
export async function dropRoutes(target: Page | BrowserContext) {
  await target.unrouteAll({ behavior: "ignoreErrors" });
  await target.route("**/no-such-request", route => route.fallback());
}

/** A page opened with `?platform=<name>` reports that system as a browser on it would, so a test can draw its key caps. */
export const platformFromAddress = (page: Page) => page.addInitScript(() => {
  const platform = new URLSearchParams(location.search).get("platform");
  if (!platform) return;
  Object.defineProperty(navigator, "platform", { value: platform });
  // Chromium reports its own system here first, so the named one has to be the only one.
  Object.defineProperty(navigator, "userAgentData", { value: undefined });
});

/** Loads every UI face, drawn or not: text that first asks for a face later would be measured in a fallback it then leaves. */
export const settleFonts = (page: Page) => page.evaluate(async () => { await Promise.allSettled([...document.fonts].map(face => face.load())); });

/** Presses Escape in a dialog opened from the keyboard: it takes focus a frame after it shows, and hears Escape only from then. */
export async function pressEscapeIn(page: Page, dialog: Locator) {
  await expect.poll(() => dialog.evaluate(node => node.contains(document.activeElement))).toBe(true);
  await page.keyboard.press("Escape");
}

/**
 * Presses the button in the frame that first draws every one of these texts, as the second press of a double click may:
 * a press sent from the test would come too late on a busy machine. Ask for it before the first press, await it after.
 */
export const pressOnceDrawn = (button: Locator, ...texts: string[]) => button.evaluate((node, wanted) => new Promise<void>(done => {
  const observer = new MutationObserver(() => {
    if (!wanted.every(text => document.body.textContent.includes(text))) return;
    observer.disconnect();
    (node as HTMLElement).click();
    done();
  });
  observer.observe(document.body, { childList: true, subtree: true, characterData: true });
}), texts);

/**
 * Lets a test hold React's next drawing back, as a busy machine does, so that an answer waits to be drawn while the
 * person types. Ask for it before the page opens; drawings that an event brings with it still happen.
 */
export async function holdDrawing(page: Page) {
  await page.addInitScript(() => {
    const post = MessagePort.prototype.postMessage;
    const waiting: (() => void)[] = [];
    let held = false;
    MessagePort.prototype.postMessage = function (...message: unknown[]) {
      const send = () => Reflect.apply(post, this, message);
      if (held) waiting.push(send);
      else send();
    };
    (window as unknown as { hold: (on: boolean) => void }).hold = on => {
      held = on;
      if (!on) for (const send of waiting.splice(0)) send();
    };
  });
  return (on: boolean) => page.evaluate(value => (window as unknown as { hold: (on: boolean) => void }).hold(value), on);
}

/** The trigger of the `SelectField` with this label: its name is the shown value, a space, then the label. */
export const selectTrigger = (page: Page, label: string) =>
  page.getByRole("button", { name: new RegExp(` ${label.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}$`) });

/**
 * Serves `code` as the page's module at `/` (any query string) from a Vite dev server, and opens a browser page for it.
 * `name` keys the dependency cache, so two test files never share one.
 */
export async function startHarness(name: string, code: string) {
  const server = await createServer({
    configFile: false,
    cacheDir: `.cache/${name}-test`,
    logLevel: "error",
    define: { "process.env.VIRT_ON": "true" },
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: `${name}-plugin`,
      resolveId: (id) => (id === "/harness.js" ? "\0harness" : undefined),
      load: (id) => (id === "\0harness" ? code : undefined),
      configureServer: (vite) => {
        vite.middlewares.use((req, res, next) => {
          if (req.url?.split("?")[0] !== "/") return next();
          res.setHeader("Content-Type", "text/html");
          res.end('<!doctype html><html lang="ko" data-experience="console"><head><title>Harness</title></head><body><div id="root"></div><script type="module" src="/harness.js"></script></body></html>');
        });
      },
    }],
  });
  await server.listen();
  const browser = await browserEngine().launch();
  const page = await browser.newPage();
  return { url: server.resolvedUrls!.local[0]!, page, close: async () => { await browser.close(); await server.close(); } };
}

/**
 * A Vite server for a test whose page loads a `*.browser-fixture` module by its URL, and a page in a browser context
 * of its own: axe opens a second page, which a browser-owned default context refuses. `name` keys the dependency cache.
 */
export async function startFixtureServer(name: string) {
  const server = await createServer({
    configFile: false,
    cacheDir: `.cache/${name}-test`,
    logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  const browser = await chromium.launch();
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 } })).newPage();
  return { url: server.resolvedUrls!.local[0]!, page, close: async () => { await browser.close(); await server.close(); } };
}

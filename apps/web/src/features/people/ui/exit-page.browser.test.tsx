// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./exit-page.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/vite-exit-page-test", logLevel: "error",
    optimizeDeps: { ...browserTestOptimizeDeps, entries: ["apps/web/src/features/people/ui/exit-page.browser-fixture.tsx"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// Home's open link opens the case at the step it names, and the page focuses that step's form once it is drawn. The form
// waits for the case's trail, so a slow trail must not cost the focus: the read is held well past a second here.
test.each(["console", "baseline"])("%s: the step a link names takes focus once a slow trail lets it draw", async look => {
  let release!: () => void;
  const held = new Promise<void>(resolve => (release = resolve));
  await page.unrouteAll();
  await page.route("**/exit-page-test*", route => route.fulfill({ contentType: "text/html", body: `<html><title>Exit case</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route("**/api/v1/**", async route => {
    if (!route.request().url().includes("/lifecycle-cases/")) return route.abort();
    await held;
    await route.fulfill({ status: 404, json: { code: "not_found" } });
  });
  const trail = page.waitForRequest(request => request.url().includes("/lifecycle-cases/"));
  await page.goto(`${server.resolvedUrls!.local[0]}exit-page-test?look=${look}`);
  await trail;
  const now = page.getByRole("heading", { name: t("exit.now", { step: t("exit.step.HQ_CONFIRMED") }), exact: true });
  await element(now).toHaveCount(0);
  // Well over the frames a focus request waits for a heading that is not drawn yet.
  await page.evaluate(() => new Promise<void>(resolve => { let frames = 0; const tick = () => (++frames > 120 ? resolve() : requestAnimationFrame(tick)); requestAnimationFrame(tick); }));
  release();
  await element(now).toBeFocused();
}, 60_000);

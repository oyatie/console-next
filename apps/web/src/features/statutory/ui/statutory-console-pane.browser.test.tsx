// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps, chromium, type Browser, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./statutory-console-pane.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/statutory-console-pane-test", logLevel: "error",
    optimizeDeps: { ...browserTestOptimizeDeps, entries: ["apps/web/src/features/statutory/ui/statutory-console-pane.browser-fixture.tsx"] },
    // The list's virtualizer reads this flag, as the app build defines it.
    define: { "process.env.VIRT_ON": "true" },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.route("**/statutory-console-pane-test", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Filing pane test</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// An action can take the open filing out of the list (an undo takes it out of the done view). Its pane then closes for good:
// kept, it would open again by itself on the next read that lists the filing and narrow the list under the reader.
test("a filing that a settled read no longer lists closes its pane, which does not reopen by itself", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}statutory-console-pane-test`);
  const pane = page.getByRole("complementary", { name: t("statutory.detailTitle"), exact: true });
  await element(pane).toBeVisible();
  await page.evaluate(() => (window as unknown as { answer: (listed: boolean) => void }).answer(false));
  await element(pane).toHaveCount(0);
  await page.evaluate(() => (window as unknown as { answer: (listed: boolean) => void }).answer(true));
  await element(page.getByRole("grid", { name: t("statutory.insurance"), exact: true })).toContainText(t("statutory.NPS"));
  await element(pane).toHaveCount(0);
});

// Following a second filing's link while one is open opens the second, even when its read answers at once from the cache.
test("a linked filing whose read is already answered opens its pane in place of the one open before", async () => {
  await page.goto(`${server.resolvedUrls!.local[0]}statutory-console-pane-test`);
  const pane = page.getByRole("complementary", { name: t("statutory.detailTitle"), exact: true });
  await element(pane).toContainText(t("statutory.NPS"));
  await page.evaluate(() => { const w = window as unknown as { link: (filing: string) => void; other: string }; w.link(w.other); });
  await element(pane).toContainText(t("statutory.NHIS"));
});

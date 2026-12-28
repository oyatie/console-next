// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { createServer, type ViteDevServer } from "vite";
import { browserEngine, browserTestOptimizeDeps, type Browser } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./run-exports-panels.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/run-exports-panels-test", logLevel: "error",
    // React Aria's collections read this flag; without it the table throws on render.
    define: { "process.env.VIRT_ON": "true" }, optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await browserEngine().launch();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("the figure of doubtful banks shows those people alone, and everybody again", async () => {
  const page = await browser.newPage();
  await page.route("**/run-exports-test", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>Preview</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.goto(`${server.resolvedUrls!.local[0]}run-exports-test`);
  const names = page.getByRole("rowheader");
  await element(names).toHaveCount(30);
  await element(names.first()).toHaveText("Person 28");
  const figure = page.getByRole("button", { name: t("payroll.exports.bank.doubtCount") });
  await figure.click();
  await element(figure).toHaveAttribute("aria-pressed", "true");
  await element(names).toHaveText(["Person 28", "Person 29"]);
  await figure.click();
  await element(names).toHaveCount(30);
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, test } from "vitest";
import { chromium, expect as browserExpect, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./company-confirm.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("en");
  server = await createServer({
    configFile: false, cacheDir: ".cache/vite-company-confirm-test",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
  await page.route("**/company-confirm-test*", (route) => route.fulfill({ contentType: "text/html", body: `<div id="root"></div><script type="module" src="${fixture}"></script>` }));
  await page.route("**/api/v1/legal-entities*", (route) => route.fulfill({ json: { items: [] } }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

/** The company question with the server's `candidates`. */
async function open(candidates: "one" | "number" | "two" | "none") {
  await page.goto(`${server.resolvedUrls!.local[0]}company-confirm-test?candidates=${candidates}`);
  await browserExpect(page.getByRole("heading", { level: 3 })).toBeVisible();
}

const confirm = () => page.getByRole("button", { name: t("importReview.company.confirm", { count: 2 }) });
const setUp = () => page.getByRole("link", { name: t("importReview.setup.company") });

test("one entity of the same name is chosen already, and one click confirms it for every row", async () => {
  await open("one");
  const proposed = page.getByRole("group", { name: t("importReview.company.proposed") });
  await browserExpect(proposed).toContainText("Synthetic Entity 1");
  await browserExpect(proposed).toContainText(t("importValues.basis.alias"));
  await browserExpect(setUp()).toHaveCount(0);
  await browserExpect(page.getByTestId("answer")).toHaveText("{}");
  await confirm().click();
  await browserExpect(page.getByTestId("answer")).toHaveText('{"synthetic-key":"00000000-0000-4000-8000-000000000001"}');
});

test("one entity with the same registration number is chosen already, with that basis", async () => {
  await open("number");
  await browserExpect(page.getByRole("group", { name: t("importReview.company.proposed") })).toContainText(t("importValues.basis.registration_number"));
  await browserExpect(confirm()).toBeVisible();
});

test("two candidates are offered with nothing chosen, beside setting the entity up", async () => {
  await open("two");
  await browserExpect(confirm()).toHaveCount(0);
  for (const name of ["Synthetic Entity 1", "Synthetic Entity 2"]) {
    await browserExpect(page.getByRole("button", { name: new RegExp(name) })).toHaveAttribute("aria-pressed", "false");
  }
  await browserExpect(setUp()).toBeVisible();
  await browserExpect(page.getByTestId("answer")).toHaveText("{}");
});

test("no candidate offers setting the entity up, with nothing chosen", async () => {
  await open("none");
  await browserExpect(confirm()).toHaveCount(0);
  await browserExpect(setUp()).toBeVisible();
  await browserExpect(page.getByTestId("answer")).toHaveText("{}");
});

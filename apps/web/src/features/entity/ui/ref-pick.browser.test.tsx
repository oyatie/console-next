// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, beforeEach, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { createServer, type ViteDevServer } from "vite";
import { browserEngine, browserTestOptimizeDeps, type Browser, type Page } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./ref-pick.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
const list = { key: "admin_region", title: "Districts", version: "2026-10-01", status: "LOADED" };
// The unfiltered first page holds the district far down; the search for it answers it alone, at the top.
const gangnam = { code: "1168000000", label: "Gangnam-gu", parent_label: "Seoul" };
const firstPage = [
  ...Array.from({ length: 23 }, (_, i) => ({ code: String(1110000000 + i * 1000000), label: `District ${i + 1}`, parent_label: "Seoul" })),
  gangnam,
  ...Array.from({ length: 26 }, (_, i) => ({ code: String(1200000000 + i * 1000000), label: `City ${i + 24}`, parent_label: "Province" })),
];
const codes = "**/api/v1/ref/lists/admin_region/codes*";
const searched = (url: string) => new URL(url).searchParams.get("q") ?? "";
const offices = [...Array.from({ length: 20 }, (_, i) => ({ code: String(100 + i), label: `Office ${i + 1}` })), { code: "220", label: "Gangnam Office" }];

let server: ViteDevServer;
let browser: Browser;
let page: Page;
let release: () => void;
let held: Promise<void>;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/ref-pick-test", logLevel: "error",
    optimizeDeps: { ...browserTestOptimizeDeps, entries: ["apps/web/src/features/entity/ui/ref-pick.browser-fixture.tsx"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage();
  await page.route("**/ref-pick-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="ko"><title>District</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route(codes, async route => {
    const q = searched(route.request().url());
    if (q) await held;
    return route.fulfill({ json: { list, items: q ? firstPage.filter(c => c.label.includes(q)) : firstPage } });
  });
  // The typed text is answered at once; any later search (the picked name written back) waits for the test.
  await page.route("**/api/v1/ref/lists/tax_office/codes*", async route => {
    const q = searched(route.request().url());
    if (q && q !== "Gangnam") await held;
    return route.fulfill({ json: { list: { ...list, key: "tax_office", title: "Tax offices" }, items: offices.filter(c => c.label.includes(q)) } });
  });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });
beforeEach(async () => {
  held = new Promise(done => { release = done; });
  // The list's unfiltered page is read when the field draws, long before anyone types.
  const unfiltered = page.waitForResponse(r => r.url().includes("/api/v1/ref/lists/admin_region/codes") && !searched(r.url()));
  await page.goto(`${server.resolvedUrls!.local[0]}ref-pick-test`);
  await unfiltered;
}, 60_000);

const district = () => page.getByRole("combobox", { name: t("capture.field.district") });
const gangnamRow = () => page.getByRole("option", { name: /Gangnam-gu/ });

// A pick is made on release: the press lands on an offered row, and the row must still be under the pointer when it is let go.
test("a district pressed while the search for the typed text is answered is the one picked on release", async () => {
  const asked = page.waitForRequest(r => searched(r.url()) === "Gangnam");
  await district().fill("Gangnam");
  await element(page.getByRole("listbox")).toBeVisible();
  // A row on offer before the search goes out, or while it is outstanding, is pressed before the answer lands.
  // With none, nothing can move under a press: the answer lands before there is a row to point at.
  const offered = async () => (await gangnamRow().count()) > 0;
  if (!(await offered()) && !(await asked.then(offered))) release();
  await gangnamRow().hover();
  await page.mouse.down();
  release();
  await element(page.getByRole("option")).toHaveCount(1);
  await page.mouse.up();
  await element(district()).toHaveValue("Gangnam-gu");
});

// Leaving the field commits its selection, and React Aria commits a selected code it cannot find among the rows as none.
for (const by of ["pointer", "keyboard"] as const) test(`a code picked by ${by} and left before the search for its written-back name answers stays picked`, async () => {
  const office = page.getByRole("combobox", { name: t("entity.field.taxOffice") });
  await office.fill("Gangnam");
  const row = page.getByRole("option", { name: /Gangnam Office/ });
  if (by === "pointer") await row.click();
  else {
    await row.waitFor();
    await office.press("ArrowDown");
    await office.press("Enter");
  }
  await element(office).toHaveValue("Gangnam Office");
  await office.press("Tab");
  await element(district()).toBeFocused();
  await element(page.locator("output")).toHaveText("220");
  release();
  await element(page.getByRole("combobox", { name: t("entity.field.taxOffice") })).toHaveValue("Gangnam Office");
  await element(page.locator("output")).toHaveText("220");
});

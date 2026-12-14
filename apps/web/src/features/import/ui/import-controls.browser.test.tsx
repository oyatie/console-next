// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { chromium, expect as browserExpect, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("./import-controls.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
const SITE = "00000000-0000-4000-8000-000000000001";
const crews = {
  run_id: "00000000-0000-4000-8000-000000000003",
  applied: false,
  crews: [{ workplace_id: SITE, workplace_name: "Synthetic Site", name: "Day Crew", crew_id: null, created: true, joined: 2, unchanged: 0, held: [] }],
  held: [],
};
let server: ViteDevServer;
let browser: Browser;
/** One page per server answer to a department create, and one for the sheet's mapping. */
const pages = {} as Record<"created" | "after go-live" | "sheet", Page>;
beforeAll(async () => {
  await loadCatalog("en");
  server = await createServer({
    configFile: false, cacheDir: ".cache/vite-import-controls-test",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  for (const setup of ["created", "after go-live", "sheet"] as const) {
    const page = pages[setup] = await browser.newPage();
    await page.route("**/import-controls-test*", (route) => route.fulfill({ contentType: "text/html", body: `<div id="root"></div><script type="module" src="${fixture}"></script>` }));
    await page.route("**/api/v1/employees/import/*/crews", (route) => route.fulfill({ json: route.request().method() === "GET" ? crews : { ...crews, applied: true } }));
    await page.route("**/api/v1/org-structure/batches", (route) => route.fulfill(setup === "after go-live"
      ? { status: 409, json: { error: { code: "phase_not_setup", message: "the organization is live" } } }
      : { json: { changes: [] } }));
  }
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

/** The screen, freshly loaded, with the server answering a department create as `setup` says. */
async function open(setup: "created" | "after go-live" | "sheet"): Promise<Page> {
  const page = pages[setup];
  await page.goto(`${server.resolvedUrls!.local[0]}import-controls-test${setup === "sheet" ? "?sheet" : ""}`);
  return page;
}

const focused = (page: Page) => page.evaluate(() => document.activeElement?.id || document.activeElement?.textContent || document.activeElement?.tagName);

test("after go-live the pressed Create gives way to the org chart link, and the focus goes with it", async () => {
  const page = await open("after go-live");
  const create = page.getByRole("button", { name: t("importReview.newUnits.create", { count: 1 }) });
  await create.focus();
  await page.keyboard.press("Enter");
  await browserExpect(page.getByRole("link", { name: t("importReview.newUnits.openOrg") })).toBeVisible();
  await expect.poll(() => focused(page)).toBe(t("importReview.newUnits.openOrg"));
});

test("created departments leave the focus on the check's heading, not on the body", async () => {
  const page = await open("created");
  await page.getByRole("button", { name: t("importReview.newUnits.create", { count: 1 }) }).focus();
  await page.keyboard.press("Enter");
  await expect.poll(() => focused(page)).toBe("import-dry");
});

test("an assignment that removes the Assign button leaves the focus on the crews card", async () => {
  const page = await open("created");
  const assign = page.getByRole("button", { name: t("importReview.crews.assign", { count: 2 }) });
  await assign.focus();
  await page.keyboard.press("Enter");
  await browserExpect(assign).toHaveCount(0);
  await expect.poll(() => focused(page)).toBe("import-crews");
});

test("a day after today for two-digit years is refused on the field, the approval stays ticked and Save stays off", async () => {
  const page = await open("sheet");
  const approval = page.getByRole("checkbox", { name: t("importSheet.map.twoDigitYears") });
  await approval.check();
  const day = page.getByRole("textbox", { name: t("importSheet.map.twoDigitYearBase") });
  await day.fill("2099-01-01");
  await day.press("Tab");
  await browserExpect(page.getByText(t("uiDate.outOfRange"))).toBeVisible();
  await browserExpect(approval).toBeChecked();
  await browserExpect(page.getByText(t("importSheet.map.problem.yearBase"))).toBeVisible();
  await browserExpect(page.getByRole("button", { name: t("importSheet.map.save", { name: "Roster" }) })).toHaveAttribute("aria-disabled", "true");
});

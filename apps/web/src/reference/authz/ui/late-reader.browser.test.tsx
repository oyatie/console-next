// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { dirname } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { chromium, expect as browserExpect, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps } from "../../../lib/browser-test";

const [fixture] = Object.values(import.meta.glob<string>("../../../lib/react/late-reader.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
const refused = { status: 403, json: { error: { code: "forbidden", message: "refused" } } };
let server: ViteDevServer;
let browser: Browser;
let screenPage: Page;
let faultPage: Page;
let shellPage: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/vite-late-reader-test",
    optimizeDeps: { ...browserTestOptimizeDeps, entries: ["apps/web/src/lib/react/late-reader.browser-fixture.tsx"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), dirname(realpathSync("node_modules/pretendard"))] } },
  });
  await server.listen();
  browser = await chromium.launch();
  screenPage = await browser.newPage();
  faultPage = await browser.newPage();
  shellPage = await browser.newPage();
  for (const page of [screenPage, faultPage, shellPage]) {
    await page.route("**/late-reader-test*", route => route.fulfill({ contentType: "text/html", body: `<div id="root"></div><script type="module" src="${fixture}"></script>` }));
  }
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

const url = (query = "") => `${server.resolvedUrls!.local[0]}late-reader-test${query}`;

const watchLoading = (page: Page) => page.evaluate(() => {
  const seen = { loading: false };
  Object.assign(window, { seen });
  new MutationObserver(() => { seen.loading ||= !!document.querySelector('[role="status"][aria-busy="true"]'); })
    .observe(document.body, { subtree: true, childList: true, attributes: true });
});

test("a refused access read stays refused when a late reader joins: the drawn screen stays and reads its list once", async () => {
  const page = screenPage;
  let authzReads = 0;
  let listReads = 0;
  let releaseList!: () => void;
  const listHeld = new Promise<void>(done => { releaseList = done; });
  await page.route("**/api/v1/me/authz", route => { authzReads++; return route.fulfill(refused); });
  await page.route("**/api/v1/change-requests?*", async route => {
    listReads++;
    await listHeld;
    await route.fulfill({ json: { items: [], total: 0, offset: 0, limit: 20 } }).catch(() => undefined);
  });
  try {
    await page.goto(url());
    const screen = page.getByRole("region", { name: "requests" });
    await browserExpect(screen).toHaveText("list on its way");
    await browserExpect.poll(() => listReads).toBe(1);
    const drawn = await screen.elementHandle();
    await watchLoading(page);
    // The rail lands while the list read is still on its way, as the shell's rail can on a slow machine.
    await page.getByRole("button", { name: "land rail" }).click();
    await browserExpect(page.getByRole("navigation", { name: "rail" })).toHaveText("rail landed");
    releaseList();
    await browserExpect(screen).toHaveText("0 requests");
    expect(authzReads).toBe(1);
    expect(listReads).toBe(1);
    expect(await drawn!.evaluate(element => element.isConnected)).toBe(true);
    expect(await page.evaluate(() => (window as unknown as { seen: { loading: boolean } }).seen.loading)).toBe(false);
  } finally {
    await page.unrouteAll({ behavior: "ignoreErrors" });
  }
});

test("a person's Retry on a failed access read still shows loading, then the answer", async () => {
  const page = faultPage;
  let fault = true;
  let releaseAnswer!: () => void;
  const answerHeld = new Promise<void>(done => { releaseAnswer = done; });
  await page.route("**/api/v1/me/authz", async route => {
    if (fault) return route.fulfill({ status: 500, json: { error: { code: "internal", message: "fault" } } });
    await answerHeld;
    await route.fulfill({ json: { user_id: "user-1", org_id: "org-1", roles: [], branch_scope: { kind: "all" }, capabilities: [] } });
  });
  try {
    await page.goto(url("?fault"));
    const retry = page.getByRole("button", { name: t("common.retry"), exact: true });
    await browserExpect(retry).toBeVisible();
    fault = false;
    await retry.click();
    // The fixture loads no design tokens, so the skeleton's bones have no height: its presence is the check.
    await browserExpect(page.locator('[role="status"][aria-busy="true"]')).toBeAttached();
    await browserExpect(retry).toHaveCount(0);
    releaseAnswer();
    await browserExpect(page.getByText("0 grants")).toBeVisible();
  } finally {
    await page.unrouteAll({ behavior: "ignoreErrors" });
  }
});

test("when the shell's route load ends, a refused settings read stays refused for the drawn screen and a failed workspace read is asked again", async () => {
  const page = shellPage;
  let settingsReads = 0;
  let workspaceReads = 0;
  await page.route("**/api/v1/settings", route => { settingsReads++; return route.fulfill(refused); });
  await page.route("**/api/v1/me/workspace", route => { workspaceReads++; return route.fulfill({ status: 503, json: { error: { code: "service_unavailable", message: "down" } } }); });
  try {
    const workspaceFailed = page.waitForResponse("**/api/v1/me/workspace");
    await page.goto(url("?navigate"));
    const policy = page.getByRole("region", { name: "policy" });
    await browserExpect.poll(() => settingsReads).toBe(1);
    // The first workspace read must have failed before the route load, or turning the shell on again would join it.
    await workspaceFailed;
    expect(workspaceReads).toBe(1);
    await browserExpect(policy.locator('[role="status"][aria-busy="true"]')).toHaveCount(0);
    const answer = await policy.innerHTML();
    await watchLoading(page);
    // Every route load turns the shell's reads off and on again.
    await page.getByRole("button", { name: "start route load" }).click();
    await page.getByRole("button", { name: "end route load" }).click();
    await browserExpect(page.getByRole("button", { name: "start route load" })).toBeVisible();
    await browserExpect.poll(() => workspaceReads).toBe(2);
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    expect(await page.evaluate(() => (window as unknown as { seen: { loading: boolean } }).seen.loading)).toBe(false);
    expect(settingsReads).toBe(1);
    expect(workspaceReads).toBe(2);
    expect(await policy.innerHTML()).toBe(answer);
  } finally {
    await page.unrouteAll({ behavior: "ignoreErrors" });
  }
});

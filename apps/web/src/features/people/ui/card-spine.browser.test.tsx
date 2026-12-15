// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { i18n, loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps, chromium, openBrowserTestPage, type Browser, type Page } from "../../../lib/browser-test";
import { authz, failure, id } from "../../../../../../e2e/mock/fixtures";
import { mockLifecycleSheets, moveDetail } from "../../../../../../e2e/mock/lifecycle-sheets";
import { mockRoute } from "../../../../../../e2e/mock/route";
import { lifecycleSheetScreens } from "../../../../../../e2e/states/lifecycle-sheets";

// The card of a person with no dated acts and one field correction, read with corrections released.
const [fixture] = Object.values(import.meta.glob<string>("./card-sections.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
  server = await createServer({ configFile: false, cacheDir: ".cache/card-spine-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), realpathSync("node_modules/pretendard")] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.route("**/card-spine-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="en"><title>Card spine</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route(url => url.pathname.startsWith("/api/"), route => route.fulfill({ status: 501, json: failure("unmocked_request") }));
  await mockLifecycleSheets(page, lifecycleSheetScreens[0]);
  const manage = { feature: "employee_directory_manage", permission: "allow" as const, branch_scope: { kind: "all" as const }, org_wide: true, scoped: false };
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: [...authz.capabilities, manage] } });
  await mockRoute(page, "get", "/api/v1/employees/{id}/records", { status: 200, json: { sections: [], items: [] } });
  await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: moveDetail });
  await mockRoute(page, "get", "/api/v1/employees/{id}/unit-position", { status: 200, json: { org_unit_id: id(4013), index: 2, total: 3, prev_id: id(4001), next_id: id(4002), pre_hire_count: 0 } });
  await mockRoute(page, "get", "/api/v1/release-toggles", { status: 200, json: { enabled: ["hr-corrections"] } });
  // The corrections read answers well after the person's other reads, as an import's ledger can on a loaded server.
  await mockRoute(page, "get", "/api/v1/employees/{id}/corrections", async () => {
    await new Promise(done => setTimeout(done, 1_500));
    return { status: 200, json: { items: [{ id: id(9101), employee_id: moveDetail.employee.id, field: "phone", before: "010-1111-2222", after: "010-3333-4444", reason_code: "TYPO", actor_id: id(9102), review_required: false, recorded_at: "2026-03-02T01:00:00Z" }], next_cursor: null } };
  });
}, 120_000);
// The card's own re-read of the corrections may still be in its delay: drop it rather than wait it out.
afterAll(async () => { i18n.set("ko"); await page?.unrouteAll({ behavior: "ignoreErrors" }); await browser?.close(); await server?.close(); });

test("a correction answered after the action history never moves the spine's foot: the card waits for both", async () => {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}card-spine-test?person=${moveDetail.employee.id}&look=console`, page.getByRole("heading", { level: 1, name: moveDetail.employee.name }));
  const spine = page.getByRole("complementary", { name: t("empCard.spine.title"), exact: true });
  const foot = spine.getByRole("button", { name: t("empCard.spine.ledger"), exact: true });
  await element(foot).toBeVisible();
  const first = await foot.boundingBox();
  // The correction is drawn on the spine, above the foot.
  await element(spine.getByText("010-3333-4444")).toBeVisible({ timeout: 10_000 });
  expect(await foot.boundingBox()).toEqual(first);
});

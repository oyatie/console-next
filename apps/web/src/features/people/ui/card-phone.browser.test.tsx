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

// The card of a person a roster without employment types brought in: no employment profile, the phone kept on the person.
const [fixture] = Object.values(import.meta.glob<string>("./card-sections.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));
let server: ViteDevServer;
let browser: Browser;
let page: Page;
const sent: unknown[] = [];
beforeAll(async () => {
  await loadCatalog("en");
  i18n.set("en");
  server = await createServer({ configFile: false, cacheDir: ".cache/card-phone-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), realpathSync("node_modules/pretendard")] } },
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.route("**/card-phone-test*", route => route.fulfill({ contentType: "text/html", body: `<html lang="en"><title>Card phone</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route(url => url.pathname.startsWith("/api/"), route => route.fulfill({ status: 501, json: failure("unmocked_request") }));
  await mockLifecycleSheets(page, lifecycleSheetScreens[0]);
  const manage = { feature: "employee_directory_manage", permission: "allow" as const, branch_scope: { kind: "all" as const }, org_wide: true, scoped: false };
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: [...authz.capabilities, manage] } });
  await mockRoute(page, "get", "/api/v1/employees/{id}/records", { status: 200, json: { sections: [], items: [] } });
  await mockRoute(page, "get", "/api/v1/employees/{id}", { status: 200, json: { ...moveDetail, employment: null, phone_e164: "010-••••-5678" } });
  await mockRoute(page, "get", "/api/v1/employees/{id}/unit-position", { status: 200, json: { org_unit_id: id(4013), index: 2, total: 3, prev_id: id(4001), next_id: id(4002), pre_hire_count: 0 } });
  await mockRoute(page, "patch", "/api/v1/employees/{id}", request => {
    sent.push(request.postDataJSON());
    return { status: 200, json: { employee_id: moveDetail.employee.id, updated_at: moveDetail.employee.updated_at, applied: ["phone"], review_required: false } };
  });
}, 120_000);
afterAll(async () => { i18n.set("ko"); await browser?.close(); await server?.close(); });

test("a phone kept without an employment profile shows on the card and its quick edit sends the correction", async () => {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}card-phone-test?person=${moveDetail.employee.id}&look=baseline`, page.getByRole("heading", { level: 1, name: moveDetail.employee.name }));
  const field = t("empCard.f.phone");
  await element(page.getByText("010-••••-5678", { exact: true })).toBeVisible();
  await page.getByRole("button", { name: t("uiRecord.markOf", { field, mark: t("uiRecord.edit") }), exact: true }).click();
  const box = page.getByRole("textbox", { name: field, exact: true });
  await box.fill("010-1234-0002");
  await box.press("Enter");
  await element.poll(() => sent).toMatchObject([{ changes: { phone: "010-1234-0002" } }]);
  expect(sent).toHaveLength(1);
});

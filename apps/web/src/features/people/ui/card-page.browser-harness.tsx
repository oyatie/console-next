// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { createServer } from "vite";
import { i18n, loadCatalog } from "@console/i18n";
import { browserTestOptimizeDeps, chromium } from "../../../lib/browser-test";
import { authz, failure, id } from "../../../../../../e2e/mock/fixtures";
import { mockLifecycleSheets, moveDetail } from "../../../../../../e2e/mock/lifecycle-sheets";
import { mockRoute } from "../../../../../../e2e/mock/route";
import { lifecycleSheetScreens } from "../../../../../../e2e/states/lifecycle-sheets";

const [fixture] = Object.values(import.meta.glob<string>("./card-sections.browser-fixture.tsx", { query: "?url", import: "default", eager: true }));

/**
 * The real personnel card page (card-sections.browser-fixture) for a manager, served by its own Vite at 1440×900 in
 * English: the person's lifecycle sheets, records and unit position answered, every other read refused. The test mocks
 * the person read itself, and anything else it needs, before it opens `url(look)`.
 */
export async function openCardHarness(name: string) {
  await loadCatalog("en");
  i18n.set("en");
  const server = await createServer({ configFile: false, cacheDir: `.cache/${name}-test`, logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [process.cwd(), realpathSync("node_modules/pretendard")] } },
  });
  await server.listen();
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
  await page.route(`**/${name}-test*`, route => route.fulfill({ contentType: "text/html", body: `<html lang="en"><title>${name}</title><div id="root"></div><script type="module" src="${fixture}"></script></html>` }));
  await page.route(url => url.pathname.startsWith("/api/"), route => route.fulfill({ status: 501, json: failure("unmocked_request") }));
  await mockLifecycleSheets(page, lifecycleSheetScreens[0]);
  const manage = { feature: "employee_directory_manage", permission: "allow" as const, branch_scope: { kind: "all" as const }, org_wide: true, scoped: false };
  await mockRoute(page, "get", "/api/v1/me/authz", { status: 200, json: { ...authz, capabilities: [...authz.capabilities, manage] } });
  await mockRoute(page, "get", "/api/v1/employees/{id}/records", { status: 200, json: { sections: [], items: [] } });
  await mockRoute(page, "get", "/api/v1/employees/{id}/unit-position", { status: 200, json: { org_unit_id: id(4013), index: 2, total: 3, prev_id: id(4001), next_id: id(4002), pre_hire_count: 0 } });
  return {
    page,
    url: (look: string) => `${server.resolvedUrls!.local[0]}${name}-test?person=${moveDetail.employee.id}&look=${look}`,
    // A test's delayed handler may still be waiting: its routes are dropped rather than waited out.
    close: async () => { i18n.set("ko"); await page.unrouteAll({ behavior: "ignoreErrors" }); await browser.close(); await server.close(); },
  };
}

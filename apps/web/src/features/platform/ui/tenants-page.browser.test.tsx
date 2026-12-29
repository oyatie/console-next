// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element, type Route } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, type Browser, type Page } from "../../../lib/browser-test";
import { AT, failure, id } from "../../../../../../e2e/mock/fixtures";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({ configFile: false, cacheDir: ".cache/tenants-page-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"], alias: [{ find: /^@console\/i18n$/, replacement: resolve("packages/i18n/src/index.ts") }] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "tenants-page-test", resolveId: key => key === "/tenants-test.js" ? "\0tenants-test" : undefined,
      load: key => key === "\0tenants-test" ? `
        import {createElement as h} from 'react'; import {createRoot} from 'react-dom/client';
        import {QueryClient,QueryClientProvider} from '@tanstack/react-query';
        import {createMemoryHistory,createRootRoute,createRoute,createRouter,RouterProvider} from '@tanstack/react-router';
        import {configure} from '@console/api'; import {loadCatalog} from '@console/i18n';
        import {TenantsPage} from '/apps/web/src/features/platform/ui/tenants-page.tsx';
        import {tenantsQuery} from '/apps/web/src/features/platform/api.ts';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        configure({baseUrl:location.origin,refresh:{kind:'cookie'},passkeys:{get:async()=>null,create:async()=>null}});
        const client=new QueryClient({defaultOptions:{queries:{retry:false}}});
        const root=createRootRoute(),app=createRoute({getParentRoute:()=>root,id:'app'});
        const route=createRoute({getParentRoute:()=>app,path:'/platform',component:TenantsPage});
        const router=createRouter({routeTree:root.addChildren([app.addChildren([route])]),history:createMemoryHistory({initialEntries:['/platform']})});
        window.refetchTenants=()=>client.refetchQueries(tenantsQuery);
        createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client},h(RouterProvider,{router})));
      ` : undefined }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage();
  await page.route("**/tenants-test", route => route.fulfill({ contentType: "text/html", body: '<html lang="ko"><title>Tenants</title><div id="root"></div><script type="module" src="/tenants-test.js"></script></html>' }));
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test.each([1440, 390].flatMap(width => [0, 9].map(initial => ({ width, initial }))))("cached tenant counts from $initial keep populated controls stable and empty actions useful at $width px", async ({ width, initial }) => {
  await page.setViewportSize({ width, height: 900 });
  let count = initial;
  let failed = false;
  await page.route("**/api/platform/orgs", route => failed ? route.fulfill({ status: 503, json: failure("service_unavailable") }) : route.fulfill({ json: Array.from({ length: count }, (_, index) => ({
    id: id(5000 + index), name: `Synthetic customer ${index + 1}`, slug: `customer-${index + 1}`, group_id: null, group_slug: null, group_name: null,
    status: "ACTIVE", created_at: AT, updated_at: AT,
  })) }));
  await page.route("**/api/platform/ops", route => route.fulfill({ json: { tenants: [], notices: [] } }));
  await page.route("**/api/platform/groups", route => route.fulfill({ json: [] }));
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}tenants-test`);
    const rows = page.locator("#tenants-list tbody tr");
    await element(page.locator("#tenants-list")).toBeVisible();
    await element(rows).toHaveCount(count);
    await page.evaluate(() => document.fonts.ready);
    const search = page.getByRole("searchbox", { name: t("tenants.search"), exact: true });
    const stats = page.getByLabel(t("tenants.stat.label"), { exact: true });
    if (initial === 0) {
      await element(search).toHaveCount(0);
      await element(stats).toHaveCount(0);
      await element(page.locator("#tenants-list").getByRole("button", { name: t("tenants.create"), exact: true })).toBeEnabled();
    } else {
      await element(search).toBeVisible();
      await search.focus();
    }
    const controls = page.locator('[data-list-find] input, header:has(#tenants-title) button');
    const before = await controls.evaluateAll(elements => elements.map(el => el.getBoundingClientRect().toJSON()));
    count = 48;
    await page.evaluate(() => (window as unknown as { refetchTenants: () => Promise<void> }).refetchTenants());
    await element(rows).toHaveCount(count);
    if (initial !== 0) {
      expect(await controls.evaluateAll(elements => elements.map(el => el.getBoundingClientRect().toJSON()))).toEqual(before);
      await element(search).toBeFocused();
    }
    await element(stats).toContainText(String(count));
    // Newly mounted view labels can request font subsets after the empty list's font wait.
    await page.evaluate(() => document.fonts.ready);
    const populated = await controls.evaluateAll(elements => elements.map(el => el.getBoundingClientRect().toJSON()));
    failed = true;
    await page.evaluate(() => (window as unknown as { refetchTenants: () => Promise<void> }).refetchTenants());
    await element(rows).toHaveCount(count);
    expect(await controls.evaluateAll(elements => elements.map(el => el.getBoundingClientRect().toJSON()))).toEqual(populated);
    const create = page.getByRole("button", { name: t("tenants.create"), exact: true });
    await element(create).toBeEnabled();
    await element(create).not.toHaveAttribute("aria-disabled", "true");
    await element(page.getByText(t("tenants.create.unavailable"), { exact: true })).toHaveCount(0);
    await create.click();
    await element(page.getByRole("dialog")).toBeVisible();
    await page.getByRole("dialog").getByRole("button", { name: t("common.cancel"), exact: true }).click();
    failed = false;
    count = 0;
    await page.evaluate(() => (window as unknown as { refetchTenants: () => Promise<void> }).refetchTenants());
    await element(rows).toHaveCount(0);
    await element(search).toHaveCount(0);
    await element(stats).toHaveCount(0);
    await element(page.locator("#tenants-list").getByRole("button", { name: t("tenants.create"), exact: true })).toBeEnabled();
    await element(create).toHaveCount(1);
    failed = true;
    await page.evaluate(() => (window as unknown as { refetchTenants: () => Promise<void> }).refetchTenants());
    await element(search).toHaveCount(0);
    await element(stats).toHaveCount(0);
    await element(create).toBeEnabled();
    await element(create).not.toHaveAttribute("aria-disabled", "true");
    await element(page.getByText(t("tenants.create.unavailable"), { exact: true })).toHaveCount(0);
  } finally { await page.unroute("**/api/platform/orgs"); await page.unroute("**/api/platform/ops"); await page.unroute("**/api/platform/groups"); }
}, 60_000);

test("on a phone a failed form download says so within the page, keeps its button's focus and can be pressed again", async () => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.route("**/api/platform/orgs", route => route.fulfill({ json: [] }));
  await page.route("**/api/platform/ops", route => route.fulfill({ json: { tenants: [], notices: [] } }));
  await page.route("**/api/platform/groups", route => route.fulfill({ json: [] }));
  const answers = [(r: Route) => r.fulfill({ status: 503, json: failure("service_unavailable") }), (r: Route) => r.abort("connectionreset"), (r: Route) => r.fulfill({ contentType: "application/octet-stream", body: "xlsx" })];
  await page.route("**/api/v1/employees/import/form/general", route => answers.shift()!(route));
  await page.goto(`${server.resolvedUrls!.local[0]}tenants-test`);
  const form = page.getByRole("button", { name: t("tenants.employeeForm"), exact: true });
  await element(form).toBeVisible();
  const before = (await form.boundingBox())!.x;
  await form.focus();
  for (const _failure of ["503", "a dropped connection"]) {
    const left = answers.length;
    await page.keyboard.press("Enter");
    await expect.poll(() => answers.length).toBe(left - 1);
    await element(page.getByRole("main").getByRole("alert")).toBeVisible();
    await element(form).not.toHaveAttribute("aria-disabled", "true");
    await element(form).toBeFocused();
    expect(await page.evaluate(() => document.scrollingElement!.scrollWidth - innerWidth)).toBe(0);
    expect((await form.boundingBox())!.x).toBe(before);
  }
  const file = page.waitForEvent("download");
  await page.keyboard.press("Enter");
  expect((await file).suggestedFilename()).toBe(t("import.form.file"));
  await element(page.getByRole("main").getByRole("alert")).toHaveCount(0);
}, 60_000);

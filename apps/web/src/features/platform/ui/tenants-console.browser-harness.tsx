// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { afterAll, afterEach, beforeAll } from "vitest";
import type { Route } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { loadCatalog } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, settleFonts, type Browser, type Page, dropRoutes } from "../../../lib/browser-test";
import { AT, id } from "../../../../../../e2e/mock/fixtures";
import type { EraseRead, OpsRecoveryRead, Org, OrgStatus } from "../api";

export const org = (status: OrgStatus, removable = true): Org => ({ id: id(5000), name: "Synthetic customer", slug: "customer", group_id: null, group_slug: null,
  group_name: null, status, removable, removal_refusal: removable ? null : "tenant_has_data", created_at: AT, updated_at: AT });
export const RECOVERY: OpsRecoveryRead = { request: null, state: null, recovery_available: false, ops_has_passkey: false, ops_enrolled: false,
  second_operator_available: true, active_accounts: 0, hold_hours: 24, code_ttl_minutes: 10 };
export const erased = (status: OrgStatus): EraseRead => ({ request: null, archived: status === "ARCHIVED", legal_hold: false, second_operator_available: true, cooling_hours: 24 });
type Answer = { status?: number; json: unknown; headers?: Record<string, string> };

/** Serves the customers page to a browser for the tests of one file. `cache` is the file's own. */
export function serveTenants(cache: string) {
  let server: ViteDevServer;
  let browser: Browser;
  let page: Page;
  const serveDocument = () => page.route("**/tenants-console-test", route => route.fulfill({ contentType: "text/html", body: '<html lang="ko"><title>Tenants</title><div id="root"></div><script type="module" src="/tenants-console-test.js"></script></html>' }));
  beforeAll(async () => {
    await loadCatalog("ko");
    server = await createServer({ configFile: false, cacheDir: cache, logLevel: "error",
      optimizeDeps: browserTestOptimizeDeps,
      resolve: { dedupe: ["react", "react-dom"], alias: [{ find: /^@console\/i18n$/, replacement: resolve("packages/i18n/src/index.ts") }] },
      server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
      plugins: [{ name: "tenants-console-test", resolveId: key => key === "/tenants-console-test.js" ? "\0tenants-console-test" : undefined,
        load: key => key === "\0tenants-console-test" ? `
          import {createElement as h} from 'react'; import {createRoot} from 'react-dom/client';
          import {QueryClient,QueryClientProvider} from '@tanstack/react-query';
          import {createMemoryHistory,createRootRoute,createRoute,createRouter,RouterProvider} from '@tanstack/react-router';
          import {configure} from '@console/api'; import {loadCatalog} from '@console/i18n';
          import {TenantsPage} from '/apps/web/src/features/platform/ui/tenants-page.tsx';
          import '/apps/web/src/app.css';
          await loadCatalog('ko');
          document.documentElement.dataset.experience='console';
          document.documentElement.dataset.theme='light';
          configure({baseUrl:location.origin,refresh:{kind:'cookie'},passkeys:{get:async()=>({id:'fixture'}),create:async()=>null}});
          const client=new QueryClient({defaultOptions:{queries:{retry:false}}});
          const root=createRootRoute(),app=createRoute({getParentRoute:()=>root,id:'app'});
          const route=createRoute({getParentRoute:()=>app,path:'/platform',component:TenantsPage});
          const router=createRouter({routeTree:root.addChildren([app.addChildren([route])]),history:createMemoryHistory({initialEntries:[location.hash.slice(1)||'/platform']})});
          createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client},h(RouterProvider,{router})));
        ` : undefined }],
    });
    await server.listen();
    browser = await browserEngine().launch();
    page = await browser.newPage();
    await serveDocument();
  }, 60_000);
  afterAll(async () => { await browser?.close(); await server?.close(); });
  afterEach(async () => {
    await page.evaluate(() => { Reflect.deleteProperty(navigator, "onLine"); dispatchEvent(new Event("online")); }).catch(() => undefined);
    await dropRoutes(page);
    await serveDocument();
  });

  /** Answers `path` with what `answer` returns once `hold` resolves, so a test can see the page before and after it lands. */
  async function held(path: string, answer: () => Answer) {
    const gate = { hold: Promise.withResolvers<void>() };
    await page.route(path, async (route: Route) => {
      await gate.hold.promise;
      await route.fulfill(answer()).catch(() => undefined);
    });
    return gate;
  }

  async function platform(orgs: () => Answer, path = "/platform") {
    await page.route("**/api/platform/ops", route => route.fulfill({ json: { tenants: [], notices: [] } }));
    await page.route("**/api/platform/groups", route => route.fulfill({ json: [] }));
    await page.route(url => url.pathname === "/api/platform/support-sessions", route => route.fulfill({ json: { sessions: [] } }));
    const list = await held("**/api/platform/orgs", orgs);
    // A fresh document per test: a hash-only change would keep the last test's app and its cache.
    await page.goto("about:blank");
    await page.goto(`${server.resolvedUrls!.local[0]}tenants-console-test#${path}`);
    await page.getByRole("heading", { level: 1 }).waitFor();
    await settleFonts(page);
    return list;
  }

  return { page: () => page, held, platform };
}

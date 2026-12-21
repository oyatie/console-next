// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, afterEach, beforeAll, beforeEach } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { browserTestOptimizeDeps, chromium, type Browser, type BrowserContext, type Page } from "../../../lib/browser-test";

export const PROFILE_FIXTURE = {
  employee_id: "emp-1",
  employment_status: "ACTIVE",
  phone_masked: "010-••••-4821",
  emergency_contacts_registered: true,
  emergency_contacts_count: 1,
  emergency_contacts: [{ name: "Minji", relation: "SPOUSE", phone_masked: "010-••••-9012" }],
  address_masked: "Pyeongtaek Godeok",
  bank_account_registered: false,
  open_change_requests: [],
};

export const WITH_BANK = {
  ...PROFILE_FIXTURE,
  bank_account_registered: true,
  bank_account: { bank_code: "088", bank_name: "Synthetic Bank", account_last4: "4567", holder_name: "Kim Synthetic", source: "HR", confirmed: false, recorded_at: "2026-12-01T00:00:00Z" },
};

/**
 * The self-edit rows mounted alone over the profile fixture (`?bank` for one with a salary account), served by one dev
 * server and browser per test file; `name` keys the file's dependency cache.
 */
export function selfEditHarness(name: string) {
  let server: ViteDevServer;
  let browser: Browser;
  let context: BrowserContext;
  const h = {
    page: undefined as unknown as Page,
    pageErrors: [] as string[],
    open: async (query = "") => {
      await h.page.goto(`${server.resolvedUrls!.local[0]}me-self-reveal-test${query}`);
      await h.page.getByRole("list", { name: t("account.selfEdit.title") }).waitFor();
    },
  };
  beforeAll(async () => {
    await loadCatalog("ko");
    server = await createServer({
      configFile: false, cacheDir: `.cache/${name}-test`, logLevel: "error",
      optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
      server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve(".")] } },
      plugins: [{
        name: "me-self-reveal-test",
        resolveId: (id) => (id === "/me-self-reveal-test.js" ? "\0me-self-reveal-test" : undefined),
        load: (id) => id === "\0me-self-reveal-test" ? `
          import { createElement as h } from "react";
          import { createRoot } from "react-dom/client";
          import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
          import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from "@tanstack/react-router";
          import { configure } from "@console/api";
          import { loadCatalog } from "@console/i18n";
          import { bindAnnouncer } from "/apps/web/src/lib/react/announce.ts";
          import { SelfEditableBody } from "/apps/web/src/features/account/ui/me-self-edit.tsx";
          await loadCatalog("ko");
          configure({ baseUrl: location.origin, refresh: { kind: "cookie" }, passkeys: { get: async () => ({ id: "proof" }), create: async () => null } });
          window.announcements = [];
          bindAnnouncer((msg) => window.announcements.push(msg));
          const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
          window.testClient = client;
          const profile = new URLSearchParams(location.search).has("bank") ? ${JSON.stringify(WITH_BANK)} : ${JSON.stringify(PROFILE_FIXTURE)};
          const profileQuery = { data: profile, isPending: false, isSuccess: true, isError: false, error: null, refetch: async () => ({ data: profile }) };
          const rootRoute = createRootRoute();
          const accountRoute = createRoute({ getParentRoute: () => rootRoute, path: "/account", component: () => h(SelfEditableBody, { employeeId: "emp-1", profileQuery }) });
          const leaveRoute = createRoute({ getParentRoute: () => rootRoute, path: "/leave", component: () => h("div", { "data-testid": "leave-route" }, "leave-route") });
          const router = createRouter({ routeTree: rootRoute.addChildren([accountRoute, leaveRoute]), history: createMemoryHistory({ initialEntries: ["/account"] }) });
          window.testNavigate = (to) => router.navigate({ to });
          const root = createRoot(document.getElementById("root"));
          window.testUnmount = () => root.unmount();
          root.render(h(QueryClientProvider, { client }, h(RouterProvider, { router })));
        ` : undefined,
        configureServer: (vite) => {
          vite.middlewares.use((req, res, next) => {
            if (req.url?.split("?")[0] !== "/me-self-reveal-test") return next();
            res.setHeader("Content-Type", "text/html; charset=utf-8");
            res.end('<!doctype html><html lang="ko"><head><title>Self Reveal</title></head><body><main id="root"></main><script type="module" src="/me-self-reveal-test.js"></script></body></html>');
          });
        },
      }],
    });
    await server.listen();
    browser = await chromium.launch();
    context = await browser.newContext();
    h.page = await context.newPage();
    h.page.on("pageerror", (err) => h.pageErrors.push(err.message));
  }, 60_000);

  afterAll(async () => { await context?.close(); await browser?.close(); await server?.close(); });

  beforeEach(async () => {
    h.pageErrors.length = 0;
    await h.page.route("**/api/v1/auth/passkey/step-up/start", (route) =>
      route.fulfill({ json: { ceremony_id: "ceremony-1", challenge: { publicKey: {} } } }),
    );
    await h.page.route("**/api/v1/me/profile/reveal", (route) => {
      const body = route.request().postDataJSON() as { field: "PHONE" | "ADDRESS" | "EMERGENCY_CONTACTS" };
      if (body.field === "PHONE") return route.fulfill({ json: { employee_id: "emp-1", field: "PHONE", value: "+821099998888", display_seconds: 10 } });
      if (body.field === "ADDRESS") return route.fulfill({ json: { employee_id: "emp-1", field: "ADDRESS", value: { road_addr_part1: "123 Godeok-ro, Pyeongtaek-si 101-202" }, display_seconds: 10 } });
      return route.fulfill({ json: { employee_id: "emp-1", field: "EMERGENCY_CONTACTS", value: [{ name: "Minji", relation: "SPOUSE", phone: "+821055559012" }], display_seconds: 10 } });
    });
  });

  afterEach(async () => { await h.page?.unrouteAll({ behavior: "ignoreErrors" }); });

  return h;
}

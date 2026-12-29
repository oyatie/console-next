// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { createServer, type ViteDevServer } from "vite";
import { expect, test, type Page } from "@playwright/test";
import { browserTestOptimizeDeps } from "../apps/web/src/lib/browser-test";
import { go, gotoAndWait, reloadAndWait } from "./flows";

// Observe longer than the two-frame publish while the loader/read is still held.
async function expectUnready(page: Page) {
  expect(await page.evaluate(async () => {
    const markers: number[] = [];
    for (let frame = 0; frame < 6; frame++) {
      await new Promise<void>(resolve => requestAnimationFrame(() => resolve()));
      markers.push(document.querySelectorAll("[data-route-ready]").length);
    }
    return markers;
  })).toEqual([0, 0, 0, 0, 0, 0]);
}

let server: ViteDevServer;
test.beforeAll(async () => {
  server = await createServer({
    configFile: false, appType: "custom", cacheDir: ".cache/vite-navigation-test",
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { alias: { "@console/api": resolve("packages/api/src"), "@console/i18n": resolve("packages/i18n/src") }, dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false },
    plugins: [{
      name: "navigation-fixture",
      configureServer(s) {
        s.middlewares.use((req, res, next) => {
          if (req.url?.includes(".") || req.url?.startsWith("/@")) return next();
          res.setHeader("Content-Type", "text/html");
          res.end('<div id="root"></div><script type="module" src="/__navigation-ready.tsx"></script>');
        });
      },
      resolveId: id => id.startsWith("/__navigation-") ? id : undefined,
      load: id => id === "/__navigation-ready.tsx" ? `
        import { lazy, Suspense } from "react";
        import { createRoot } from "react-dom/client";
        import { onlineManager, QueryClient, QueryClientProvider } from "@tanstack/react-query";
        import { createRoute, createRouter, lazyRouteComponent, Navigate, Outlet, RouterProvider } from "@tanstack/react-router";
        import { root } from "/apps/web/src/routes/app.ts";
        import { ReadSkeleton } from "/apps/web/src/ui/skeleton/skeleton.tsx";
        window.addEventListener("network-online", event => onlineManager.setOnline(event.detail));
        const shell = createRoute({ getParentRoute: () => root, id: "shell", component: () => <main><Outlet /></main> });
        const start = createRoute({ getParentRoute: () => shell, path: "/", component: () => <h1>Start</h1> });
        const sections = ["/people", "/org"].map(path => createRoute({ getParentRoute: () => shell, path, component: () => <h1>{path}</h1> }));
        const destination = createRoute({
          getParentRoute: () => shell, path: "/destination",
          validateSearch: s => ({ revision: String(s.revision ?? "") }),
          loader: () => fetch("/loader"),
          component: lazyRouteComponent(() => import("/__navigation-screen.tsx"), "Screen"),
        });
        const redirect = createRoute({ getParentRoute: () => shell, path: "/redirect", component: () => <Navigate to="/destination" search={{ revision: "redirect" }} /> });
        const Suspended = lazy(() => import("/__navigation-suspended.tsx"));
        const suspended = createRoute({ getParentRoute: () => shell, path: "/suspended", component: () => <Suspense fallback={<ReadSkeleton />}><Suspended /></Suspense> });
        const standalone = createRoute({ getParentRoute: () => root, path: "/document", component: () => <Suspense fallback={null}><main><Suspended /></main></Suspense> });
        createRoot(document.getElementById("root")).render(
          <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
            <RouterProvider router={createRouter({ routeTree: root.addChildren([shell.addChildren([start, destination, redirect, suspended, ...sections]), standalone]) })} />
          </QueryClientProvider>);
      ` : id === "/__navigation-screen.tsx" ? `
        import { useQuery } from "@tanstack/react-query";
        export function Screen() {
          const q = useQuery({ queryKey: ["navigation", location.search], queryFn: () => fetch("/read" + location.search).then(r => r.text()) });
          return <><h1>Destination</h1>{q.isPending ? <p role="status">Loading</p> : <button>{q.data}</button>}</>;
        }
      ` : id === "/__navigation-suspended.tsx" ? `
        import { useQuery } from "@tanstack/react-query";
        import { ReadSkeleton } from "/apps/web/src/ui/skeleton/skeleton.tsx";
        export default function Screen() {
          const q = useQuery({ queryKey: ["primary"], queryFn: () => fetch("/primary").then(r => r.text()) });
          return q.isPending ? <ReadSkeleton layout="record" /> : <>
            <h1 ref={element => { if (element) requestAnimationFrame(() => requestAnimationFrame(() => { element.dataset.presented = ""; })); }}>{q.data}</h1>
            <div hidden><ReadSkeleton /></div><div inert><ReadSkeleton /></div>
            <div style={{ visibility: "hidden" }}><ReadSkeleton /></div>
          </>;
        }
      ` : undefined,
    }],
  });
  await server.listen();
});
test.afterAll(async () => { await server?.close(); });

for (const path of ["/suspended", "/document"]) test(`a suspended screen at ${path} never reports ready before its chunk and primary read render`, async ({ page }) => {
  await page.addInitScript(() => {
    const reports: { heading: string | null; presented: boolean }[] = [];
    new MutationObserver(records => {
      for (const record of records) if (record.oldValue === null && (record.target as HTMLElement).hasAttribute("data-route-ready")) {
        const heading = document.querySelector("h1");
        reports.push({ heading: heading?.textContent ?? null, presented: heading?.hasAttribute("data-presented") ?? false });
      }
      Object.assign(window, { readyReports: reports });
    }).observe(document, { subtree: true, attributes: true, attributeOldValue: true, attributeFilter: ["data-route-ready"] });
  });
  const chunk = Promise.withResolvers<void>();
  const read = Promise.withResolvers<void>();
  await page.route("**/__navigation-suspended.tsx", async route => { await chunk.promise; await route.continue(); });
  await page.route("**/primary", async route => { await read.promise; await route.fulfill({ body: "Rendered content" }); });
  const requested = page.waitForRequest("**/__navigation-suspended.tsx");
  await page.goto(new URL(path, server.resolvedUrls!.local[0]).href);
  await requested;
  try {
    if (path === "/suspended") await expect(page.locator('[data-read-layout="list"]')).toBeAttached();
    else await expect(page.getByRole("main")).toHaveCount(0);
    await page.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
    await expect(page.locator("[data-route-ready]")).toHaveCount(0);
    chunk.resolve();
    await expect(page.locator('main [data-read-layout="record"]')).toBeAttached();
    await expect(page.locator("[data-route-ready]")).toHaveCount(0);
    read.resolve();
    await expect(page.getByRole("heading", { name: "Rendered content" })).toBeVisible();
    await expect(page.locator("[data-route-ready]")).toHaveAttribute("data-route-ready", path);
    expect(await page.evaluate(() => (window as unknown as { readyReports: { heading: string | null; presented: boolean }[] }).readyReports)).toEqual([{ heading: "Rendered content", presented: true }]);
  } finally { chunk.resolve(); read.resolve(); }
});

test("go waits for the destination render, loader and initial read before absence assertions", async ({ page }) => {
  await page.goto(server.resolvedUrls!.local[0]!);
  await expect(page.getByRole("heading", { name: "Start" })).toBeVisible();
  const loader = Promise.withResolvers<void>();
  const read = Promise.withResolvers<void>();
  await page.route("**/loader", async route => { await loader.promise; await route.fulfill({ body: "loaded" }); });
  await page.route("**/read?*", async route => { await read.promise; await route.fulfill({ body: "Late action" }); });
  const started = page.waitForRequest("**/loader");
  let returned = false;
  const navigating = go(page, "/destination?revision=first").then(() => { returned = true; });
  await started;
  // Planted false green: URL is already correct and the previous main is still visible.
  await expect(page).toHaveURL(/destination\?revision=first$/);
  await expect(page.getByRole("button", { name: "Late action" })).toHaveCount(0);
  await expectUnready(page);
  expect(returned, "go must still be waiting for the route loader").toBe(false);
  loader.resolve();
  await expect(page.getByRole("heading", { name: "Destination" })).toBeVisible();
  await expect(page.locator("[data-route-ready]")).toHaveCount(0);
  await expectUnready(page);
  expect(returned, "a heading alone must not skip the destination read").toBe(false);
  read.resolve();
  await navigating;
  // With old go(), the same immediate absence assertion above wrongly passes after navigation.
  await expect(page.getByRole("button", { name: "Late action" })).toBeVisible();
  await expect(page.getByRole("main").getByRole("status")).toHaveCount(0);

  // Same-path search navigation and redirects must identify the new committed route, not reuse its old marker.
  await go(page, "/destination?revision=second");
  await expect(page.getByRole("button", { name: "Late action" })).toBeVisible();
  await go(page, "/redirect", true);
  await expect(page).toHaveURL(/destination\?revision=redirect$/);
  await expect(page.getByRole("button", { name: "Late action" })).toBeVisible();
});

test("go also waits on a fresh page and repeated navigation to the same URL", async ({ page }) => {
  await go(page, server.resolvedUrls!.local[0]!);
  await expect(page.getByRole("heading", { name: "Start" })).toBeVisible();
  await go(page, "/");
  await expect(page.getByRole("heading", { name: "Start" })).toBeVisible();
});

test("a paused destination read is not ready until it resumes and renders", async ({ page }) => {
  await page.goto(server.resolvedUrls!.local[0]!);
  await expect(page.getByRole("heading", { name: "Start" })).toBeVisible();
  await page.route("**/loader", route => route.fulfill({ body: "loaded" }));
  await page.route("**/read?*", route => route.fulfill({ body: "Resumed action" }));
  await page.evaluate(() => window.dispatchEvent(new CustomEvent("network-online", { detail: false })));
  let returned = false;
  const navigating = go(page, "/destination?revision=paused").then(() => { returned = true; });
  await expect(page.getByRole("main").getByRole("status")).toHaveText("Loading");
  await expect(page.locator("[data-route-ready]")).toHaveCount(0);
  await expectUnready(page);
  expect(returned, "a paused read still owes the destination its answer").toBe(false);
  await page.evaluate(() => window.dispatchEvent(new CustomEvent("network-online", { detail: true })));
  await navigating;
  await expect(page.getByRole("button", { name: "Resumed action" })).toBeVisible();
});

test("a missing route signal cannot produce a green absence check", async ({ page }) => {
  await page.route("**/*", route => route.fulfill({ contentType: "text/html", body: "<main><h1>Unready</h1></main>" }));
  await page.goto(server.resolvedUrls!.local[0]!);
  page.setDefaultTimeout(200);
  await expect(go(page, "/destination")).rejects.toThrow("page.waitForFunction: Timeout");
});

for (const load of ["goto", "reload"] as const) {
  test(`a full load (${load}) returns once a late page is ready, and names one that never is`, async ({ page }) => {
    const address = new URL("/destination?revision=slow", server.resolvedUrls!.local[0]).href;
    const loaded = (limit?: number) => load === "goto" ? gotoAndWait(page, address, limit) : reloadAndWait(page, limit);
    const read = Promise.withResolvers<void>();
    await page.route("**/loader", route => route.fulfill({ body: "loaded" }));
    await page.goto(address);
    await page.route("**/read?*", async route => { await read.promise; await route.fulfill({ body: "Late action" }); });
    let returned = false;
    const loading = loaded().then(() => { returned = true; });
    await expect(page.getByRole("main").getByRole("status")).toHaveText("Loading");
    await expectUnready(page);
    expect(returned, "the page still waits for its read").toBe(false);
    read.resolve();
    await loading;
    expect(await page.getByRole("button", { name: "Late action" }).count()).toBe(1);
    await page.route("**/*", route => route.fulfill({ contentType: "text/html", body: "<main><h1>Unready</h1></main>" }));
    await expect(loaded(200)).rejects.toThrow(`The page at ${address} never said it was ready`);
  });
}

test("go refuses an unexpected redirect unless mayRedirect is explicit", async ({ page }) => {
  await page.route("**/loader", route => route.fulfill({ body: "loaded" }));
  await page.route("**/read?*", route => route.fulfill({ body: "Redirected action" }));
  await go(page, server.resolvedUrls!.local[0]!);
  page.setDefaultTimeout(1000);
  await expect(go(page, "/redirect")).rejects.toThrow("page.waitForFunction: Timeout");
  await expect(page.getByRole("button", { name: "Redirected action" })).toBeVisible();
  await go(page, "/redirect", true);
  await expect(page).toHaveURL(/destination\?revision=redirect$/);
});

for (const stale of ["routeKey", "routeReady"] as const) {
  test(`go refuses a marker with stale ${stale} even when the other identity matches`, async ({ page }) => {
    await page.route("**/*", route => route.fulfill({ contentType: "text/html", body: '<main><h1>Previous screen</h1></main><span hidden data-route-ready data-route-key></span>' }));
    await page.goto(server.resolvedUrls!.local[0]!);
    // Isolate an uncommitted history entry from the router's independent pending/reads guards.
    await page.evaluate(stale => {
      const marker = document.querySelector<HTMLElement>("[data-route-ready]")!;
      history.replaceState({ __TSR_key: "previous" }, "");
      marker.dataset.routeKey = history.state.__TSR_key;
      marker.dataset.routeReady = location.pathname + location.search + location.hash;
      const push = history.pushState.bind(history);
      history.pushState = (state, unused, url) => {
        push(state, unused, url);
        if (stale !== "routeKey") marker.dataset.routeKey = history.state.__TSR_key;
        if (stale !== "routeReady") marker.dataset.routeReady = location.pathname + location.search + location.hash;
      };
    }, stale);
    page.setDefaultTimeout(200);
    await expect(go(page, "/destination?revision=next")).rejects.toThrow("page.waitForFunction: Timeout");
  });
}

test("measure ready-route navigation without fixed waits", async ({ page }, testInfo) => {
  await go(page, server.resolvedUrls!.local[0]!);
  await expect(page.getByRole("heading", { name: "Start" })).toBeVisible();
  const iterations = 20;
  const start = performance.now();
  for (let i = 0; i < iterations; i++) await go(page, "/");
  const elapsed = performance.now() - start;
  console.log(`navigation-wall ${testInfo.project.name}: ${iterations} navigations in ${elapsed.toFixed(1)} ms`);
  await expect(page.getByRole("heading", { name: "Start" })).toBeVisible();
});


test("routes reach ready without the optional browser visibility API", async ({ page }) => {
  await page.addInitScript(() => { Reflect.deleteProperty(Element.prototype, "checkVisibility"); });
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.message));
  for (const path of ["/people", "/", "/org"]) {
    await page.goto(new URL(path, server.resolvedUrls!.local[0]).href);
    await expect(page.locator("main h1")).toBeVisible();
    await expect(page.locator("[data-route-ready]")).toHaveAttribute("data-route-ready", path);
  }
  expect(errors).toEqual([]);
});

test("a permanently busy shell region cannot hold up the route content", async ({ page }) => {
  await page.addInitScript(() => {
    document.addEventListener("DOMContentLoaded", () => {
      const rail = document.createElement("aside");
      rail.setAttribute("aria-busy", "true");
      rail.textContent = "Loading navigation";
      document.body.append(rail);
    });
  });
  await page.goto(server.resolvedUrls!.local[0]!);
  await expect(page.locator("aside[aria-busy=true]")).toBeVisible();
  await expect(page.locator("[data-route-ready]")).toHaveAttribute("data-route-ready", "/");
});

for (const nativeVisibility of [true, false]) test(`DOM-only content changes revoke and restore readiness (native visibility=${nativeVisibility})`, async ({ page }) => {
  if (!nativeVisibility) await page.addInitScript(() => { Reflect.deleteProperty(Element.prototype, "checkVisibility"); });
  await page.goto(server.resolvedUrls!.local[0]!);
  const marker = page.locator("[data-route-ready]");
  const main = page.getByRole("main");
  await expect(marker).toHaveAttribute("data-route-ready", "/");
  // No router or query update follows these mutations: the observer must notice them itself.
  await main.evaluate(element => element.setAttribute("aria-busy", "true"));
  await expect(marker).toHaveCount(0);
  await main.evaluate(element => element.removeAttribute("aria-busy"));
  await expect(marker).toHaveAttribute("data-route-ready", "/");
  await main.evaluate(element => {
    const pending = document.createElement("div");
    pending.setAttribute("aria-busy", "true");
    pending.textContent = "Loading content";
    element.append(pending);
  });
  await expect(marker).toHaveCount(0);
  // Fixed-position content has no offsetParent, but still holds up readiness.
  await main.locator("[aria-busy]").evaluate(element => { element.style.position = "fixed"; });
  await page.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))));
  await expect(marker).toHaveCount(0);
  await main.locator("[aria-busy]").evaluate(element => { element.style.visibility = "hidden"; });
  await expect(marker).toHaveAttribute("data-route-ready", "/");
  await main.locator("[aria-busy]").evaluate(element => { element.style.visibility = "visible"; });
  await expect(marker).toHaveCount(0);
  await main.locator("[aria-busy]").evaluate(element => element.remove());
  await expect(marker).toHaveAttribute("data-route-ready", "/");
  await main.evaluate(element => element.setAttribute("hidden", ""));
  await expect(marker).toHaveCount(0);
  await page.locator("main").evaluate(element => element.removeAttribute("hidden"));
  await expect(marker).toHaveAttribute("data-route-ready", "/");
});

for (const attribute of ["aria-hidden", "inert", "class"]) test(`DOM-only ${attribute} changes revoke and restore readiness`, async ({ page }) => {
  await page.goto(server.resolvedUrls!.local[0]!);
  const marker = page.locator("[data-route-ready]");
  await expect(marker).toHaveAttribute("data-route-ready", "/");
  await page.getByRole("main").evaluate((main, attribute) => {
    const style = document.createElement("style");
    style.textContent = ".concealed { visibility: hidden; }";
    const busy = document.createElement("div");
    busy.textContent = "Loading content";
    busy.setAttribute("aria-busy", "true");
    busy.setAttribute(attribute, attribute === "class" ? "concealed" : attribute === "aria-hidden" ? "true" : "");
    main.append(style, busy);
  }, attribute);
  // Settle childList publication first so only the attribute mutation can trigger the observer.
  await page.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => requestAnimationFrame(() => resolve())))));
  await expect(marker).toHaveAttribute("data-route-ready", "/");
  const busy = page.locator("main [aria-busy]");
  await busy.evaluate((element, attribute) => element.removeAttribute(attribute), attribute);
  await expectUnready(page);
  await busy.evaluate((element, attribute) => element.setAttribute(attribute, attribute === "class" ? "concealed" : attribute === "aria-hidden" ? "true" : ""), attribute);
  await expect(marker).toHaveAttribute("data-route-ready", "/");
});

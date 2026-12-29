// SPDX-License-Identifier: LicenseRef-Proprietary
import { browserTestOptimizeDeps, dropRoutes } from "../../../lib/browser-test";
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { chromium, type Browser, type Page } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/unplaced-test", logLevel: "error",
    define: { "process.env.VIRT_ON": "true" },
    optimizeDeps: browserTestOptimizeDeps,
    resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "unplaced-test",
      resolveId: (id) => id === "/unplaced-test.js" ? "\0unplaced-test" : undefined,
      load: (id) => id === "\0unplaced-test" ? `
        import {createElement as h} from 'react'; import {createRoot} from 'react-dom/client';
        import {QueryClient,QueryClientProvider} from '@tanstack/react-query';
        import {createMemoryHistory,createRootRoute,createRouter,RouterContextProvider} from '@tanstack/react-router';
        import {configure} from '@console/api'; import {loadCatalog} from '@console/i18n';
        import {UnplacedPage} from '/apps/web/src/features/people/ui/unplaced-page.tsx';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        configure({baseUrl:location.origin,refresh:{kind:'cookie'},passkeys:{get:async()=>null,create:async()=>null}});
        const client=new QueryClient({defaultOptions:{queries:{retry:false}}});
        const router=createRouter({routeTree:createRootRoute(),history:createMemoryHistory({initialEntries:['/people/unplaced']})});
        createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client},
          h(RouterContextProvider,{router},h(UnplacedPage))));
      ` : undefined,
      configureServer: (vite) => { vite.middlewares.use((req, res, next) => {
        if (req.url !== "/unplaced-test" && req.url !== "/unplaced-console-test") return next();
        res.setHeader("Content-Type", "text/html");
        // The Console shell's main is a scrolling flex column between 72px of bars above and the 24px status bar.
        res.end(req.url === "/unplaced-test"
          ? '<html lang="ko"><title>Unplaced</title><div id="root"></div><script type="module" src="/unplaced-test.js"></script></html>'
          : '<html lang="ko" data-experience="console"><title>Unplaced</title><main id="root" style="position:fixed;inset:72px 0 24px;height:auto;display:flex;flex-direction:column;overflow:auto"></main><script type="module" src="/unplaced-test.js"></script></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await chromium.launch();
  page = await browser.newPage();
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); }, 60_000);

test.each([1440, 390].flatMap(width => ["SETUP", "OPERATING"].map(phase => ({ width, phase }))))(
  "an empty company-mapping response keeps the queue controls fixed at $width px in $phase",
  async ({ width, phase }) => {
    await page.setViewportSize({ width, height: 900 });
    let release!: () => void;
    const pending = new Promise<void>(done => { release = done; });
    await page.route("**/api/v1/**", async route => {
      const path = new URL(route.request().url()).pathname;
      if (path.endsWith("/unmapped-companies")) await pending;
      const data = path.endsWith("/unplaced") ? { count: 1, items: [{ employee_id: "person", name: "김직원", company: "한빛", legal_entity_id: "entity", workplace_id: "workplace", reason: "unit_unknown", source_org_unit: "인사팀" }] }
        : path.endsWith("/legal-entities") ? { items: [{ id: "entity", name: "한빛" }] }
        : path.endsWith("/org-structure") ? { entities: [] }
        : path.endsWith("/checklist") ? { phase }
        : { items: [] };
      await route.fulfill({ json: data });
    });
    try {
      await page.goto(`${server.resolvedUrls!.local[0]}unplaced-test`);
      const tabs = page.getByRole("group", { name: "법인", exact: true });
      const pick = page.getByRole("button", { name: /「인사팀」/ });
      await pick.waitFor();
      const loading = page.getByRole("status", { name: "불러오는 중…", exact: true });
      expect(await loading.count()).toBe(1);
      await page.evaluate(() => document.fonts.ready.then(() => undefined));
      const before = await Promise.all([tabs, pick].map(control => control.boundingBox()));
      release();
      await loading.waitFor({ state: "detached" });
      const after = await Promise.all([tabs, pick].map(control => control.boundingBox()));
      expect(after).toEqual(before);
    } finally {
      release();
      await dropRoutes(page);
    }
  },
);

test.each([1440, 390])(
  "a populated company-mapping response below the panes keeps the queue controls fixed at $width px",
  async (width) => {
    await page.setViewportSize({ width, height: 900 });
    let release!: () => void;
    const pending = new Promise<void>(done => { release = done; });
    await page.route("**/api/v1/**", async route => {
      const path = new URL(route.request().url()).pathname;
      if (path.endsWith("/unmapped-companies")) await pending;
      const data = path.endsWith("/unplaced") ? { count: 1, items: [{ employee_id: "person", name: "Kim", company: "Hanbit", legal_entity_id: "entity", workplace_id: "workplace", reason: "unit_unknown", source_org_unit: "HR" }] }
        : path.endsWith("/unmapped-companies") ? { items: [{ company_text: "OldSaeon", employees: 2 }] }
        : path.endsWith("/legal-entities") ? { items: [{ id: "entity", name: "Hanbit", workplaces: [{ id: "workplace", current: { name: "HQ" }, is_primary: true }] }] }
        : path.endsWith("/org-structure") ? { entities: [] }
        : path.endsWith("/checklist") ? { phase: "OPERATING" }
        : { items: [] };
      await route.fulfill({ json: data });
    });
    try {
      await page.goto(`${server.resolvedUrls!.local[0]}unplaced-test`);
      const tabs = page.getByRole("group").first();
      const pick = page.getByRole("button", { name: /HR/ });
      await pick.waitFor();
      const loading = page.getByRole("status").first();
      expect(await loading.count()).toBe(1);
      await page.evaluate(() => document.fonts.ready.then(() => undefined));
      const before = await Promise.all([tabs, pick].map(control => control.boundingBox()));
      release();
      await loading.waitFor({ state: "detached" });
      await page.getByText(/OldSaeon/).waitFor();
      const after = await Promise.all([tabs, pick].map(control => control.boundingBox()));
      expect(after).toEqual(before);
    } finally {
      release();
      await dropRoutes(page);
    }
  },
);

test("Console: the head's back link keeps its place when the queue read lands at 1280x720", async () => {
  await page.setViewportSize({ width: 1280, height: 720 });
  let release!: () => void;
  const pending = new Promise<void>(done => { release = done; });
  await page.route("**/api/v1/**", async route => {
    const path = new URL(route.request().url()).pathname;
    if (path.endsWith("/unplaced")) await pending;
    const data = path.endsWith("/unplaced") ? { count: 1, items: [{ employee_id: "person", name: "Kim", company: "Hanbit", legal_entity_id: "entity", workplace_id: "workplace", reason: "unit_unknown", source_org_unit: "HR" }] }
      : path.endsWith("/legal-entities") ? { items: [{ id: "entity", name: "Hanbit" }] }
      : path.endsWith("/org-structure") ? { entities: [] }
      : path.endsWith("/checklist") ? { phase: "SETUP" }
      : { items: [] };
    await route.fulfill({ json: data });
  });
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}unplaced-console-test`);
    // The crumb back to the people list is the head's way out; it holds still while the queue lands.
    const back = page.getByRole("navigation", { name: t("uiCrumbs.label"), exact: true }).getByRole("link", { name: t("people.title"), exact: true });
    await back.waitFor();
    await page.evaluate(() => document.fonts.ready.then(() => undefined));
    const before = await back.boundingBox();
    release();
    await page.getByRole("button", { name: /「HR」/ }).waitFor();
    expect(await back.boundingBox()).toEqual(before);
  } finally {
    release();
    await dropRoutes(page);
  }
});

test("Console: every desk control stays reachable when the desk is shorter than its panes at 1280x720", async () => {
  await page.setViewportSize({ width: 1280, height: 720 });
  await page.route("**/api/v1/**", async route => {
    const path = new URL(route.request().url()).pathname;
    const data = path.endsWith("/unplaced") ? { count: 1, items: [{ employee_id: "person", name: "Kim", company: "Hanbit", legal_entity_id: "entity", workplace_id: "workplace", reason: "unit_unknown", source_org_unit: "HR" }] }
      : path.endsWith("/unmapped-companies") ? { items: [{ company_text: "OldSaeon", employees: 2 }] }
      : path.endsWith("/legal-entities") ? { items: [{ id: "entity", name: "Hanbit", workplaces: [{ id: "workplace", current: { name: "HQ" }, is_primary: true }] }] }
      : path.endsWith("/org-structure") ? { entities: [] }
      : path.endsWith("/checklist") ? { phase: "OPERATING" }
      : { items: [] };
    await route.fulfill({ json: data });
  });
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}unplaced-console-test`);
    await page.getByText(/OldSaeon/).waitFor();
    const buttons = page.locator("main button:visible");
    expect(await buttons.count()).toBeGreaterThan(0);
    const covered: string[] = [];
    for (const button of await buttons.all()) {
      await button.scrollIntoViewIfNeeded();
      const hit = await button.evaluate(el => {
        const box = el.getBoundingClientRect();
        return el.contains(document.elementFromPoint(box.x + box.width / 2, box.y + box.height / 2));
      });
      if (!hit) covered.push((await button.textContent()) ?? "");
    }
    expect(covered).toEqual([]);
  } finally {
    await dropRoutes(page);
  }
});

test("a refused placement is shown at once, however long the lists take to be read again", async () => {
  await page.setViewportSize({ width: 1280, height: 720 });
  let asked = false;
  await page.route("**/api/v1/**", async route => {
    const path = new URL(route.request().url()).pathname;
    if (path.endsWith("/bulk/preview")) {
      asked = true;
      return route.fulfill({ json: { refusals: [{ employee_id: "person", code: "stale_record", message: "" }] } });
    }
    // Every list asked for again after the refusal never answers.
    if (asked) return;
    const data = path.endsWith("/unplaced") ? { count: 1, items: [{ employee_id: "person", name: "Kim", company: "Hanbit", legal_entity_id: "entity", workplace_id: "workplace", reason: "unit_unknown", source_org_unit: "HR" }] }
      : path.endsWith("/org-units") ? { items: [{ id: "site", name: "HQ", kind: "SITE", status: "ACTIVE", headcount: 1, parentId: null }, { id: "team", name: "HR team", kind: "DEPARTMENT", status: "ACTIVE", headcount: 1, parentId: "site" }] }
      : path.endsWith("/legal-entities") ? { items: [{ id: "entity", current: { name: "Hanbit" }, workplaces: [{ id: "workplace", default_branch_id: "branch", current: { name: "HQ" }, is_primary: true }] }] }
      : path.endsWith("/org-structure") ? { entities: [{ id: "entity", kind: "LEGAL_ENTITY", children: [{ id: "workplace", kind: "WORKPLACE", org_unit_id: "site", children: [{ id: "team", kind: "DEPARTMENT", org_unit_id: "team", children: [] }] }] }] }
      : path.endsWith("/checklist") ? { phase: "SETUP", steps: [] }
      : { items: [] };
    await route.fulfill({ json: data });
  });
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}unplaced-console-test`);
    // Clicked, not pressed: the table gives the focus to its first row when a program focuses a box in its head, and
    // Playwright focuses twice, so the key goes down on the box and up on the row.
    await page.locator("label").filter({ has: page.getByRole("checkbox") }).first().click();
    await page.getByRole("button", { name: /HR team/ }).click();
    await expect.poll(() => page.getByRole("list", { name: t("unplaced.refused.list", { n: 1 }), exact: true }).getByText(t("unplaced.why.stale_record")).count(), { timeout: 5000 }).toBe(1);
  } finally {
    await dropRoutes(page);
  }
});

test("people who never had a workplace are placed from their hire date after go-live, without a date being asked", async () => {
  await page.setViewportSize({ width: 1280, height: 720 });
  const sent: unknown[] = [];
  await page.route("**/api/v1/**", async route => {
    const path = new URL(route.request().url()).pathname;
    if (route.request().method() === "POST") sent.push(route.request().postDataJSON());
    const data = path.endsWith("/bulk/preview") ? { refusals: [] }
      : path.endsWith("/lifecycle-events/bulk") ? { batch_id: "batch", items: [] }
      : path.endsWith("/unplaced") ? { count: 1, items: [{ employee_id: "person", name: "Kim", company: null, legal_entity_id: null, workplace_id: null, reason: "no_place", source_org_unit: null, hire_date: "2024-03-04" }] }
      : path.endsWith("/org-units") ? { items: [{ id: "site", name: "HQ", kind: "SITE", status: "ACTIVE", headcount: 1, parentId: null }] }
      : path.endsWith("/legal-entities") ? { items: [{ id: "entity", current: { name: "Hanbit" }, workplaces: [{ id: "workplace", default_branch_id: "branch", placement_admits_from: "2026-12-29", current: { name: "HQ" }, is_primary: true }] }] }
      : path.endsWith("/org-structure") ? { entities: [{ id: "entity", kind: "LEGAL_ENTITY", children: [{ id: "workplace", kind: "WORKPLACE", org_unit_id: "site", children: [] }] }] }
      : path.endsWith("/checklist") ? { phase: "OPERATING", steps: [] }
      : { items: [] };
    await route.fulfill({ json: data });
  });
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}unplaced-console-test`);
    const when = page.getByRole("group", { name: t("unplaced.when"), exact: true });
    await when.waitFor();
    expect(await page.getByLabel(t("lifecycle.date")).count()).toBe(0);
    await page.locator("label").filter({ has: page.getByRole("checkbox") }).first().click();
    // The workplace opened after they were hired: the screen says they start there that day, before anything is pressed.
    await page.getByText(t("unplaced.opensLater", { site: "HQ", date: "2026. 12. 29.", n: 1 })).waitFor();
    await when.getByRole("button", { name: t("unplaced.when.date"), exact: true }).click();
    await page.getByLabel(t("lifecycle.date")).first().waitFor();
    await when.getByRole("button", { name: t("unplaced.when.hire"), exact: true }).click();
    await page.getByRole("button", { name: t("unplaced.target.toSite"), exact: true }).click();
    await expect.poll(() => sent).toMatchObject([1, 2].map(() => ({ event_type: "TRANSFER", employee_ids: ["person"], to_org_unit_id: "site", place_from_hire: true })));
  } finally {
    await dropRoutes(page);
  }
});

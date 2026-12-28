// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { expect as dom, type Browser, type Page, type Route } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps } from "../../../lib/browser-test";
import { EMPLOYMENT_TYPE, label } from "../../../lib/labels";

let server: ViteDevServer, browser: Browser, page: Page;
const address = () => `${server.resolvedUrls!.local[0]}roster-receipt-test`;
const RECEIPT = "3 people transferred as of 2026-12-11";
type ReceiptStore = { bulkReceipt: { peek: () => unknown } };
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/roster-receipt-test", logLevel: "error",
    define: { "process.env.VIRT_ON": "true" }, optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "roster-receipt-test",
      resolveId: id => id === "/roster-receipt-test.js" ? "\0roster-receipt-test" : undefined,
      load: id => id === "\0roster-receipt-test" ? `
        import { createElement as h } from 'react'; import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
        import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
        import { configure } from '@console/api'; import { loadCatalog } from '@console/i18n';
        import { RosterPage } from '/apps/web/src/features/people/ui/roster-page';
        import { ConsoleStatusBar } from '/apps/web/src/shell/console/console-status-bar';
        import { bulkReceipt } from '/apps/web/src/features/people/api/bulk-receipt';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        // A bulk appointment recorded on the appointments tab, handed to the roster before it mounts.
        window.bulkReceipt = bulkReceipt;
        if (!location.search) bulkReceipt.hand(${JSON.stringify(RECEIPT)}, [{ id: 'batch', count: 3 }]);
        configure({ baseUrl:location.origin, refresh:{kind:'cookie'}, passkeys:{get:async()=>null,create:async()=>null} });
        const client = new QueryClient({ defaultOptions:{queries:{retry:false}} });
        const root = createRootRoute(), app = createRoute({getParentRoute:()=>root,id:'app'});
        const people = createRoute({getParentRoute:()=>app,path:'people',validateSearch:search=>search,component:()=>[h('input',{key:'find','aria-label':'Find'}),h('main',{key:'main'},h(RosterPage,{manage:true})),h(ConsoleStatusBar,{key:'bar',currentTitle:'',inboxExact:true})],beforeLoad:()=>({peopleAccess:{unplaced:{domain:'hr_basic',level:'edit',tenant:true}}})});
        const away = createRoute({getParentRoute:()=>app,path:'away',component:()=>h('p',null,'Away')});
        const router = createRouter({routeTree:root.addChildren([app.addChildren([people,away])]),history:createMemoryHistory({initialEntries:['/people?unit=department']})});
        // A person was given a department on another page: the counts kept from the last visit are out of date.
        window.change = async () => { await router.navigate({to:'/away'}); await client.invalidateQueries({refetchType:'none'}); };
        window.back = () => router.navigate({to:'/people',search:{unit:'sales'}});
        createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client},h(RouterProvider,{router})));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (req.url?.split("?")[0] !== "/roster-receipt-test") return next();
        res.setHeader("Content-Type", "text/html");
        res.end('<html lang="ko"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Roster</title><div id="root"></div><script type="module" src="/roster-receipt-test.js"></script></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 900 } });
  page.setDefaultTimeout(8_000);
  await page.route("**/api/v1/**", route => {
    const answers: Record<string, unknown> = {
      "/api/v1/access/me": { is_ops: true, entries: [] },
      "/api/v1/org-structure": { entities: [] },
      // The server always names this setting; without it the page draws itself again and again.
      "/api/v1/settings": { items: [{ key: "hr.contract_soon_days", value: 60 }] },
    };
    return route.fulfill({ json: answers[new URL(route.request().url()).pathname] ?? { items: [] } });
  });
  // Every file of the page is built on its first read, which no test should wait for.
  await page.goto(address());
  await dom(page.locator("#people-title")).toBeVisible({ timeout: 45_000 });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

// The control that recorded it stayed behind on the other tab, so a keyboard has no place on this page until the heading takes it.
test("a bulk receipt handed to the roster shows there once and puts focus on the heading, however late both are drawn", async () => {
  const code = Promise.withResolvers<void>(), reads = Promise.withResolvers<void>();
  const held = (until: Promise<void>) => async (route: Route) => { await until; await route.fallback(); };
  await page.route("**/roster-console.tsx*", held(code.promise));
  await page.route("**/api/v1/employees**", held(reads.promise));
  const heading = page.locator("#people-title");
  await page.goto(address());
  // Taken: left waiting, it would show again on the next roster this tab opens.
  await page.waitForFunction(() => (window as unknown as Partial<ReceiptStore>).bulkReceipt?.peek() === null);
  // Longer than a focus move waits for a heading that is not there.
  await page.waitForTimeout(1500);
  await dom(heading).toHaveCount(0);
  code.resolve();
  await dom(heading).toBeFocused();
  reads.resolve();
  await dom(page.getByRole("status").filter({ hasText: RECEIPT })).toBeVisible();
  await dom(heading).toBeFocused();
});

test("somebody already typing elsewhere keeps the focus when the list comes late with a receipt", async () => {
  const code = Promise.withResolvers<void>();
  await page.route("**/roster-console.tsx*", async route => { await code.promise; await route.fallback(); });
  await page.goto(address());
  const find = page.getByLabel("Find", { exact: true });
  await find.pressSequentially("wor");
  code.resolve();
  await dom(page.locator("#people-title")).toBeVisible();
  await dom(page.getByRole("status").filter({ hasText: RECEIPT })).toBeVisible();
  await page.evaluate(async () => { for (let frames = 0; frames < 6; frames += 1) await new Promise(requestAnimationFrame); });
  await page.keyboard.type("d");
  await dom(find).toHaveValue("word");
});

/**
 * From now on, looks at every control and heading outside the list and its bar on every frame. The answer names what
 * moved, changed its width or went, and whatever else the bottom bar said than the list's own facts.
 */
async function watch() {
  await page.evaluate(own => {
    const watched = [...document.querySelectorAll("main a, main button, main input, main section > div:first-child")].filter(el => el.checkVisibility() && !el.closest("[role=grid], [data-selection-bar]"));
    const at = watched.map(el => el.getBoundingClientRect()), found = new Set<string>(), bar = document.querySelector("body footer[data-surface=chrome]")!;
    if (watched.length < 20) found.add(`only ${watched.length} watched`);
    const look = () => {
      watched.forEach((el, i) => {
        const { x, y, width } = el.getBoundingClientRect(), was = at[i]!;
        if (Math.max(Math.abs(x - was.x), Math.abs(y - was.y), Math.abs(width - was.width)) > 0.5) found.add(`${el.getAttribute("aria-label") ?? el.textContent} ${el.isConnected ? [x - was.x, y - was.y, width - was.width] : "went"}`);
      });
      if (!bar.textContent!.includes(own)) found.add(`bottom bar: ${bar.textContent}`);
      frame = requestAnimationFrame(look);
    };
    let frame = requestAnimationFrame(look);
    (window as unknown as { found: () => string[] }).found = () => { cancelAnimationFrame(frame); return [...found]; };
  }, t("people.status.barSort", { label: t("people.col.name") }));
  return () => page.evaluate(() => (window as unknown as { found: () => string[] }).found());
}

const PEOPLE = Array.from({ length: 12 }, (_, i) => ({ id: String(i), name: `Person ${i}`, employee_number: `E-${i}`, status: "ACTIVE" }));
/** Twelve people at work in each of the `workplaces`, in one team of the first where `placed`, nobody on leave; the counts take a moment. */
let placed = true;
async function openRoster(...workplaces: string[]) {
  if (!workplaces.length) workplaces = ["Seoul"];
  await page.route("**/api/v1/**", async route => {
    const url = new URL(route.request().url()), nobody = url.searchParams.get("status") === "ON_LEAVE", total = nobody ? 0 : 12;
    const at = (value: string) => nobody ? [] : [{ value, count: total }];
    const answers: Record<string, unknown> = {
      "/api/v1/me/authz": { capabilities: [{ feature: "excel_download", permission: "allow", branch_scope: { kind: "all" }, org_wide: true, scoped: false }] },
      "/api/v1/legal-entities": { items: [{ id: "alpha", current: { name: "Alpha" }, workplaces: workplaces.map((name, i) => ({ id: `place-${i}`, current: { name } })) }] },
      "/api/v1/employees": { total, next_cursor: null, items: PEOPLE.slice(0, total) },
      "/api/v1/employees/facets": { total, status: [{ value: "ACTIVE", count: 12 }], employment_type: [...at("REGULAR"), ...at("CONTRACT"), ...at("PART_TIME")], legal_entity: at("alpha"), workplace: workplaces.flatMap((_, i) => at(`place-${i}`)), review: {},
        departments: nobody || !placed ? [] : [{ id: "sales", name: "Sales", parent_id: null, legal_entity_id: "alpha", workplace_id: "place-0", count: total }] },
    };
    if (nobody || url.pathname.endsWith("/facets")) await new Promise(done => setTimeout(done, 200));
    return url.pathname in answers ? route.fulfill({ json: answers[url.pathname] }) : route.fallback();
  });
  await page.goto(`${address()}?plain`);
  await dom(page.getByRole("button", { name: t("roster.export"), exact: true })).toBeEnabled();
  await dom(page.getByRole("checkbox", { name: placed && workplaces.length === 1 ? "Sales" : workplaces[0] })).toBeVisible();
}

test("nothing outside the list and its bar moves while people are ticked, and the bar downloads the ticked ones", async () => {
  await openRoster();
  const bar = page.locator("[data-selection-bar]"), named = { name: t("roster.export"), exact: true };
  const tick = (row: RegExp) => page.getByRole("grid").getByRole("row", { name: row }).locator("label", { has: page.getByRole("checkbox") }).click();
  const found = await watch();
  for (const name of ["Person 3", "Person 4", "Person 6"]) await tick(new RegExp(name));
  await dom(bar.getByRole("status")).toContainText("3");
  await bar.getByRole("button", { name: t("uiLongTable.selection.clear") }).click();
  await dom(bar.getByRole("button")).toHaveCount(0);
  expect(await found()).toEqual([]);

  await tick(/Person 5/);
  const dialog = page.getByRole("dialog", { name: t("roster.export.title") });
  await bar.getByRole("button", named).click();
  await dom(dialog.getByRole("button", { name: t("roster.export.ticked", { count: 1 }), exact: true })).toBeVisible();
  await page.keyboard.press("Escape");
  await dom(dialog).toBeHidden();
  // The head's own download stands for the list as filtered, whoever is ticked.
  await page.getByRole("button", named).first().click();
  await dom(dialog.getByRole("button", { name: t("roster.export.commit", { count: 12 }), exact: true })).toBeVisible();
  await dom(dialog.getByText(t("roster.export.whom"))).toHaveCount(0);
}, 45_000);

// The address of this page has a place chosen already, as a link from the organisation gives it.
test("a filter that finds nobody leaves every place where it was, at 0, and the head and the bottom bar as they are", async () => {
  await openRoster();
  const found = await watch();
  await page.getByRole("button", { name: t("roster.status.ON_LEAVE"), exact: true }).click();
  await dom(page.getByText(t("people.noMatch.title"))).toBeVisible();
  expect(await found()).toEqual([]);
  for (const place of ["Alpha", "Seoul", "Sales"]) await dom(page.locator("main label", { has: page.getByRole("checkbox", { name: place }) })).toHaveText(`${place}0`);
}, 45_000);

// The place's name stands beside the search. At 1280 px it used to push the register button onto a line of its own, and
// the filters down from under the pointer that had just ticked one.
test("filters ticked and taken off leave the head and every other filter where they are, however long the place's name", async () => {
  const workplace = "Gyeonggi South Integrated Logistics Center Site Two";
  await openRoster(workplace);
  const chip = (name: string) => page.getByRole("button", { name: t("people.narrowed.remove", { name }), exact: true });
  await chip(t("people.rail.org")).click();
  const box = (name: string) => page.locator("main label", { has: page.getByRole("checkbox", { name }) });
  await dom(page.locator("main li:has(> button[aria-label])")).toHaveCount(0);
  const found = await watch(), regular = label(EMPLOYMENT_TYPE, "REGULAR");
  await box(workplace).click();
  await dom(chip(workplace)).toBeVisible();
  await box(regular).click();
  await dom(chip(regular)).toBeVisible();
  await chip(workplace).click();
  await dom(chip(workplace)).toHaveCount(0);
  await chip(regular).click();
  await dom(chip(regular)).toHaveCount(0);
  expect(await found()).toEqual([]);
}, 45_000);

test("every filter's name and every place offered beside it can be pressed at each width, and the head's own buttons keep their end", async () => {
  const workplace = "Gyeonggi South Integrated Logistics Center Site Two";
  await openRoster(workplace, "Gyeonggi North Logistics Center", "Gyeonggi East Logistics Center");
  const chip = (name: string) => page.getByRole("button", { name: t("people.narrowed.remove", { name }), exact: true });
  const box = (name: string) => page.locator("main label", { has: page.getByRole("checkbox", { name }) });
  /** What of the names and offers lies outside the window or under something else, and how far the head's last button is from the window's end. */
  const look = async () => {
    const found: string[] = [];
    for (const width of [1440, 1280, 1024, 390]) {
      await page.setViewportSize({ width, height: 900 });
      found.push(`${width} ${await page.evaluate(() => {
        const at = (el: Element) => el.getBoundingClientRect(), buttons = [...document.querySelectorAll("[data-narrowed] button")];
        const lost = buttons.filter(el => { const { x, y, width: w, height: h } = at(el); return x < 0 || x + w > innerWidth || !el.contains(document.elementFromPoint(x + w / 2, y + h / 2)); });
        const last = Math.max(...[...document.querySelectorAll("header:has(#people-title) button")].filter(el => !el.closest("[data-narrowed]") && el.checkVisibility()).map(el => at(el).right));
        return `${innerWidth - last} ${lost.map(el => el.getAttribute("aria-label") ?? el.textContent)}`;
      })}`);
    }
    return found;
  };
  try {
    await chip(t("people.rail.org")).click();
    await dom(page.locator("main li:has(> button[aria-label])")).toHaveCount(0);
    const was = await look();
    await page.setViewportSize({ width: 1280, height: 900 });
    await box(workplace).click();
    await dom(chip(workplace)).toBeVisible();
    expect(await look(), "one place").toEqual(was);
    await page.setViewportSize({ width: 1280, height: 900 });
    for (const kind of ["REGULAR", "CONTRACT", "PART_TIME"]) await box(label(EMPLOYMENT_TYPE, kind)).click();
    await dom(chip(label(EMPLOYMENT_TYPE, "PART_TIME"))).toBeVisible();
    expect(await look(), "four names").toEqual(was);
    await page.getByRole("searchbox", { name: t("roster.find") }).fill("Logistics");
    await dom(page.locator("[data-narrowed] > button")).toHaveCount(3);
    expect(await look(), "three offers beside them").toEqual(was);
  } finally {
    await page.setViewportSize({ width: 1280, height: 900 });
  }
}, 45_000);

test("coming back to the list after a change elsewhere, the sections below the tree and the chosen place's chip are drawn once, in their place", async () => {
  placed = false;
  await openRoster();
  await page.evaluate(() => (window as unknown as { change: () => Promise<void> }).change());
  placed = true;
  await page.evaluate(() => {
    const seen = new Set<string>();
    const look = () => {
      for (const heading of document.querySelectorAll("main section > div:first-child")) seen.add(`${heading.textContent} ${heading.getBoundingClientRect().y}`);
      for (const chip of document.querySelectorAll("main li:has(> button[aria-label])")) if (chip.checkVisibility({ visibilityProperty: true })) seen.add(`${chip.textContent} ${chip.getBoundingClientRect().right}`);
      requestAnimationFrame(look);
    };
    look();
    Object.assign(window, { seen: () => [...seen] });
    return (window as unknown as { back: () => Promise<void> }).back();
  });
  await dom(page.getByRole("checkbox", { name: "Sales" })).toBeVisible();
  const seen = await page.evaluate(async () => {
    for (let frames = 0; frames < 6; frames += 1) await new Promise(requestAnimationFrame);
    return (window as unknown as { seen: () => string[] }).seen();
  });
  expect(seen.map(at => at.replace(/ [\d.]+$/, "")).sort()).toEqual([t("people.rail.org"), t("people.rail.empType"), t("people.rail.missing"), t("people.rail.upcoming"), "Sales"].sort());
}, 45_000);

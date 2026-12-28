// SPDX-License-Identifier: LicenseRef-Proprietary
import { realpathSync } from "node:fs";
import { resolve } from "node:path";
import { expect as dom, type Browser, type Page, type Route } from "@playwright/test";
import { createServer, type ViteDevServer } from "vite";
import { afterAll, beforeAll, expect, test } from "vitest";
import { loadCatalog, t } from "@console/i18n";
import { browserEngine, browserTestOptimizeDeps, settleFonts } from "../../../lib/browser-test";

let server: ViteDevServer, browser: Browser, page: Page;
beforeAll(async () => {
  await loadCatalog("ko");
  server = await createServer({
    configFile: false, cacheDir: ".cache/roster-layout-test", logLevel: "error",
    define: { "process.env.VIRT_ON": "true" }, optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{
      name: "roster-layout-test",
      resolveId: id => id === "/roster-layout-test.js" ? "\0roster-layout-test" : undefined,
      load: id => id === "\0roster-layout-test" ? `
        import { createElement as h, useState } from 'react'; import { createRoot } from 'react-dom/client';
        import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
        import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
        import { configure } from '@console/api'; import { loadCatalog, t } from '@console/i18n';
        import { RosterHead } from '/apps/web/src/features/people/ui/roster-head';
        import { RosterPage } from '/apps/web/src/features/people/ui/roster-page';
        import { RosterFilters } from '/apps/web/src/features/people/ui/roster-filters';
        import { RosterTable } from '/apps/web/src/features/people/ui/roster-table';
        import { RosterSavedViews } from '/apps/web/src/features/people/ui/roster-saved-views';
        import { OPTIONAL_COLUMNS as DEFAULT_COLUMNS } from '/apps/web/src/features/people/domain/columns';
        import { Button, ToggleButton } from '/apps/web/src/ui/button/button';
        import { ConsoleStatusBar } from '/apps/web/src/shell/console/console-status-bar';
        import '/apps/web/src/app.css';
        await loadCatalog('ko');
        configure({ baseUrl:location.origin, refresh:{kind:'cookie'}, passkeys:{get:async()=>null,create:async()=>null} });
        const client = new QueryClient({ defaultOptions:{queries:{retry:false}} });
        // Every shown read is read again, as after a live change.
        window.rereadRoster = () => void client.invalidateQueries();
        function Fixture() {
          const [slot,setSlot] = useState(null), [table,setTable] = useState(false);
          const noop = () => {};
          // ?list: the roster itself, three people far down a long list; =record leaves a record open beside it.
          const list = new URLSearchParams(location.search).get('list');
          if (list) return h('main',{style:{width:new URLSearchParams(location.search).get('width')}},
            h(RosterTable,{consoleMode:true,density:'compact',today:'2026-01-01',shown:DEFAULT_COLUMNS,label:t('people.table'),hasMore:false,onLoadMore:noop,empty:null,onSort:noop,selection:{kind:'ids',ids:new Set()},onSelectionChange:noop,
              rowIndex:row=>12344+Number(row.id),activeRowId:list==='record'?'2':undefined,
              rows:['1','2','3'].map(id=>({id,name:'Kim Seoyeon',employee_number:'E-000102'+id,status:'ACTIVE',hire_date:'2025-09-28',company:'Northwind',org_unit:'Assembly',employment_type:'REGULAR'}))}));
          if (new URLSearchParams(location.search).has('counts')) return h('div',null,h('main',null,h(RosterPage,{manage:true})),h(ConsoleStatusBar,{currentTitle:'',inboxExact:true}));
          if (new URLSearchParams(location.search).has('unit')) return h('main',{style:{width:new URLSearchParams(location.search).get('width')}},
            h(RosterPage,{manage:true,switcher:h('div',{className:'row'},h(ToggleButton,{pressed:true},t('people.tab.employees')),h(ToggleButton,{pressed:false},t('people.tab.accounts')))}));
          return h('div',null,
            h(Button,{onClick:()=>setTable(value=>!value)},t('common.retry')),
            h('main',{style:{maxWidth:new URLSearchParams(location.search).get('width')}},
              h(RosterHead,{manage:true,status:'current',review:[],soonDays:table?60:undefined,onView:noop,
                switcher:h('div',{className:'row'},h(ToggleButton,{pressed:true},t('people.tab.employees')),h(ToggleButton,{pressed:false},t('people.tab.accounts')))}),
              h(RosterFilters,{status:'current',review:[],soonDays:60,
                counts:{status:{totals:{ACTIVE:0,ON_LEAVE:0,PRE_HIRE:0,EXITED:0},failed:[]},review:{totals:{contractSoon:0},failed:[]}},
                onChange:noop,findSlot:setSlot,density:'regular',onDensity:noop,
                tools:h('span',{style:{display:'contents'}},h(Button,{onClick:noop},t('roster.columns.title')),h(RosterSavedViews,{filters:{},onApply:noop}))}),
              table && h(RosterTable,{rows:[],today:'2026-01-01',shown:DEFAULT_COLUMNS,density:'regular',label:t('people.table'),hasMore:false,onLoadMore:noop,empty:null,loading:true,find:{label:t('roster.find'),onFind:noop},findSlot:slot})));
        }
        const root = createRootRoute(), app = createRoute({getParentRoute:()=>root,id:'app'});
        const people = createRoute({getParentRoute:()=>app,path:'people',validateSearch:search=>search,component:Fixture,beforeLoad:()=>({peopleAccess:{unplaced:{domain:'hr_basic',level:'edit',tenant:true}}})});
        const router = createRouter({routeTree:root.addChildren([app.addChildren([people])]),history:createMemoryHistory({initialEntries:['/people'+(new URLSearchParams(location.search).has('unit')?'?unit=department':'')]})});
        createRoot(document.getElementById('root')).render(h(QueryClientProvider,{client},h(RouterProvider,{router})));
      ` : undefined,
      configureServer: vite => { vite.middlewares.use((req, res, next) => {
        if (!req.url?.startsWith("/roster-layout-test?")) return next();
        res.setHeader("Content-Type", "text/html");
        res.end('<html lang="ko"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Roster</title><div id="root"></div><script type="module" src="/roster-layout-test.js"></script></html>');
      }); },
    }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage();
  await page.route("**/api/v1/**", route => {
    const answers: Record<string, unknown> = {
      "/api/v1/access/me": { is_ops: true, entries: [] },
      "/api/v1/org-structure": { entities: [] },
      "/api/v1/settings": { items: [{ key: "hr.contract_soon_days", value: 60 }] },
    };
    return route.fulfill({ json: answers[new URL(route.request().url()).pathname] ?? { items: [] } });
  });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

test("the unfiltered roster reads the organization chart when its scope picker opens", async () => {
  let requests = 0;
  const chart = "**/api/v1/org-structure";
  const respond = (route: Route) => {
    requests++;
    return route.fulfill({ json: { entities: [] } });
  };
  const counts = "**/api/v1/employees/facets?**";
  const held = Promise.withResolvers<void>();
  const answerCounts = async (route: Route) => {
    await held.promise;
    await route.fulfill({ json: { total: 7, legal_entity: [], workplace: [] } });
  };
  await page.route(chart, respond);
  await page.route(counts, answerCounts);
  try {
    await page.goto(`${server.resolvedUrls!.local[0]}roster-layout-test?scope`);
    const trigger = page.getByRole("button", { name: t("roster.scope.open", { scope: t("roster.scope.all") }), exact: true });
    await dom(trigger).toBeVisible();
    expect(requests).toBe(0);
    await trigger.click();
    await dom(page.getByRole("dialog", { name: t("roster.scope.title") })).toBeVisible();
    await expect.poll(() => requests).toBe(1);
    await dom(page.getByRole("option", { name: t("roster.scope.all"), exact: true })).toBeVisible();
    await dom(page.getByText(t("roster.scope.sum", { list: "", n: 0 }), { exact: true })).toHaveCount(0);
    held.resolve();
    await dom(page.getByText(t("roster.scope.sum", { list: "", n: 7 }), { exact: true })).toBeVisible();
  } finally {
    held.resolve();
    await page.unroute(counts, answerCounts);
    await page.unroute(chart, respond);
  }
});

test.each([1012, 1172, 760, 390].flatMap(width => ["light", "dark"].map(theme => ({ width, theme }))))("roster filters stay in place when the table search mounts and unmounts at $width px in $theme", async ({ width, theme }) => {
  await page.setViewportSize({ width: width === 390 ? width : 1280, height: 900 });
  await page.goto(`${server.resolvedUrls!.local[0]}roster-layout-test?width=${width}px`);
  await dom(page.getByRole("button", { name: t("roster.scope.open", { scope: t("roster.scope.all") }), exact: true })).toBeVisible();
  await settleFonts(page);
  await page.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
  const filters = page.getByRole("group", { name: t("people.filter.label"), exact: true });
  const controls = filters.getByRole("button");
  const positions = () => controls.evaluateAll(elements => elements.map(el => { const r = el.getBoundingClientRect(); return [r.x, r.y, r.width, r.height]; }));
  const before = await filters.boundingBox();
  const beforeControls = await positions();
  const toggle = page.getByRole("button", { name: t("common.retry"), exact: true });
  await toggle.click();
  await dom(page.getByRole("searchbox", { name: t("roster.find"), exact: true })).toBeVisible();
  expect(await filters.boundingBox()).toEqual(before);
  expect(await positions()).toEqual(beforeControls);
  const search = await page.getByRole("searchbox").boundingBox();
  expect(search!.x).toBeGreaterThanOrEqual(0);
  expect(search!.x + search!.width).toBeLessThanOrEqual(page.viewportSize()!.width);
  await toggle.click();
  await dom(page.getByRole("searchbox")).toHaveCount(0);
  expect(await filters.boundingBox()).toEqual(before);
  expect(await positions()).toEqual(beforeControls);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
});

test.each([1012, 880, 390].flatMap(width => ["light", "dark"].map(theme => ({ width, theme }))))("a unit-filtered roster loading zero rows keeps its filter band at $width px in $theme", async ({ width, theme }) => {
  let release!: () => void;
  const pending = new Promise<void>(resolve => { release = resolve; });
  const respond = async (route: Route) => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/api/v1/employees") {
      await pending;
      return route.fulfill({ json: { items: [], total: 0, next_cursor: null } });
    }
    if (path === "/api/v1/employees/facets") return route.fulfill({ json: { total: 0, status: [], review: {
      contract_ended: 0, contract_ending_before: 0, identity_review_required: 0, home_branch_review_required: 0,
      register_review_required: 0, lifecycle_apply_failed: 0, department_missing: 0,
    } } });
    return route.fallback();
  };
  await page.route("**/api/v1/**", respond);
  try {
    await page.setViewportSize({ width: width === 390 ? width : 1280, height: 900 });
    const requested = page.waitForRequest(request => new URL(request.url()).pathname === "/api/v1/employees" && new URL(request.url()).searchParams.get("org_unit_id") === "department");
    await page.goto(`${server.resolvedUrls!.local[0]}roster-layout-test?width=${width}px&unit=department`);
    await requested;
    const search = page.getByRole("searchbox", { name: t("roster.find"), exact: true });
    await dom(search).toBeVisible();
    await settleFonts(page);
    await page.locator("html").evaluate((el, value) => { el.dataset.theme = value; }, theme);
    const head = page.locator("header:has(#people-title)");
    const headBefore = await head.boundingBox();
    const searchBefore = await search.boundingBox();
    release();
    await dom(page.getByRole("heading", { name: t("people.noMatch.title"), exact: true })).toBeVisible();
    expect(await head.boundingBox()).toEqual(headBefore);
    expect(await search.boundingBox()).toEqual(searchBefore);
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
    const reset = page.getByRole("button", { name: t("people.filter.reset"), exact: true });
    await dom(reset).toBeVisible();
    await reset.click();
    await dom(reset).toHaveCount(0);
  } finally {
    release();
    await page.unroute("**/api/v1/**", respond);
  }
});

// The list's own width on a 1440 and a 1280 px window, alone and beside an open record.
test.each([{ width: 1220, list: "alone" }, { width: 1060, list: "alone" }, { width: 780, list: "record" }, { width: 620, list: "record" }])("places, employee numbers and hire dates are whole in a $width px list ($list)", async ({ width, list }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(`${server.resolvedUrls!.local[0]}roster-layout-test?width=${width}px&list=${list}`);
  const grid = page.getByRole("grid", { name: t("people.table"), exact: true });
  await dom(grid.getByText("12345", { exact: true })).toBeVisible();
  await settleFonts(page);
  const cells = await grid.evaluate(el => [...el.querySelectorAll<HTMLElement>("[role=columnheader], [role=gridcell], [role=rowheader]")].filter(cell => /^\d{5}$|^E-\d{7}$|^\d{4}-\d{2}-\d{2}$/.test(cell.textContent!.trim())).map(cell => {
    const text = document.createRange();
    text.selectNodeContents(cell);
    const box = cell.getBoundingClientRect(), style = getComputedStyle(cell);
    const inner = [...cell.querySelectorAll<HTMLElement>("*")].some(x => x.scrollWidth > x.clientWidth && getComputedStyle(x).overflow !== "visible" && getComputedStyle(x).display !== "inline");
    return { text: cell.textContent!.trim(), cut: inner || text.getBoundingClientRect().right > box.right - parseFloat(style.paddingRight) + 0.5, need: Math.ceil(text.getBoundingClientRect().width + parseFloat(style.paddingLeft) + parseFloat(style.paddingRight)), has: Math.round(box.width) };
  }));
  expect(cells).toHaveLength(9);
  expect(cells.filter(cell => cell.cut)).toEqual([]);
  // Every column fits beside the record on the wider window; the narrower one scrolls the list.
  const over = await grid.evaluate(el => [...el.querySelectorAll("[role=columnheader]")].at(-1)!.getBoundingClientRect().right - el.getBoundingClientRect().right);
  if (width > 620) expect(over).toBeLessThanOrEqual(1);
});

// From 768 to 1023 px the page itself scrolls, so the column of filters is as long as they and the list are.
test("below the desktop width the button that clears the filters stays in view and in place while they and the list come in", async () => {
  const held = Promise.withResolvers<void>();
  const respond = async (route: Route) => {
    const path = new URL(route.request().url()).pathname;
    if (!["/api/v1/legal-entities", "/api/v1/employees"].includes(path)) return route.fallback();
    await held.promise;
    return route.fulfill({ json: path === "/api/v1/employees"
      ? { total: 40, next_cursor: null, items: Array.from({ length: 40 }, (_, i) => ({ id: String(i), name: `Person ${i}`, employee_number: `E-${i}`, status: "ACTIVE" })) }
      : { items: [{ id: "alpha", current: { name: "Alpha" }, workplaces: [] }] } });
  };
  await page.route("**/api/v1/**", respond);
  try {
    await page.setViewportSize({ width: 1000, height: 600 });
    await page.goto(`${server.resolvedUrls!.local[0]}roster-layout-test?counts`);
    // As the shell holds it: the main region is as high as the window leaves it, and scrolls.
    await page.addStyleTag({ content: "main { height: 500px; overflow: auto; }" });
    const clear = page.getByRole("button", { name: t("people.rail.clear"), exact: true });
    await dom(clear).toBeVisible();
    await settleFonts(page);
    const before = await clear.boundingBox();
    expect(before!.y + before!.height).toBeLessThanOrEqual(500);
    held.resolve();
    await dom(page.getByRole("checkbox", { name: "Alpha" })).toBeVisible();
    await dom(page.getByRole("grid").getByText("Person 1", { exact: true })).toBeVisible();
    expect(await clear.boundingBox()).toEqual(before);
    // The last box a keyboard reaches is not left under it.
    const last = page.getByRole("checkbox", { name: t("people.rail.contractEnding") });
    await last.focus();
    const box = (await last.boundingBox())!;
    expect(box.y + box.height).toBeLessThanOrEqual((await clear.boundingBox())!.y);
  } finally {
    held.resolve();
    await page.unroute("**/api/v1/**", respond);
  }
});

/** The whole page in a development build, read again up to five times: near 15 s on a slow GitHub machine. */
const WHOLE_PAGE = 30_000;

// The roster with every count on it: `answer` says how many people a read's filter holds, by the list and by the counts.
async function openCounts(answer: (url: URL) => { listed: number; counted: number }) {
  const respond = async (route: Route) => {
    const url = new URL(route.request().url()), { listed, counted } = answer(url);
    if (url.pathname === "/api/v1/employees") return route.fulfill({ json: { total: listed, next_cursor: null, items: Array.from({ length: Math.min(listed, 3) }, (_, i) => ({ id: String(i), name: `Person ${i}`, employee_number: `E-${i}`, status: "ACTIVE" })) } });
    if (url.pathname !== "/api/v1/employees/facets") return route.fallback();
    // Counts that disagree with the list are the newer ones.
    if (counted !== listed) await new Promise(done => setTimeout(done, 200));
    return route.fulfill({ json: { total: counted, status: [{ value: "ACTIVE", count: counted }], employment_type: ["REGULAR", "CONTRACT", "PART_TIME"].map(value => ({ value, count: counted })), review: {
      contract_ended: 0, contract_ending_before: 0, identity_review_required: 0, home_branch_review_required: counted,
      register_review_required: counted, lifecycle_apply_failed: 0, department_missing: 0,
    } } });
  };
  await page.route("**/api/v1/**", respond);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto(`${server.resolvedUrls!.local[0]}roster-layout-test?counts`);
  const foot = page.locator("main footer");
  return {
    foot,
    settled: async (count: number, status: "ACTIVE" | "ON_LEAVE" = "ACTIVE") => {
      await dom(page.getByRole("region", { name: t("people.index.label"), exact: true }).getByText(t("people.index.total", { total: count }), { exact: true })).toBeVisible();
      await dom(foot.getByRole("link", { name: t("people.foot.missingCount", { count }), exact: true })).toBeVisible();
      await dom(page.getByRole("contentinfo", { name: t("shell.status.label"), exact: true })).toContainText(t("people.status.barCount", { status: t(`roster.status.${status}`), count }));
    },
    /** Where every line of words outside the list starts, with its digits left out. */
    starts: () => page.evaluate(() => {
      const words = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT), at: string[] = [];
      while (words.nextNode()) {
        const el = words.currentNode.parentElement!, range = document.createRange();
        range.selectNodeContents(words.currentNode);
        const { x, y } = range.getBoundingClientRect();
        if (!el.closest("[role=grid], script") && el.checkVisibility({ visibilityProperty: true })) at.push(`${words.currentNode.textContent!.replace(/[\d,]+/, "#")} ${x.toFixed(1)},${y.toFixed(1)}`);
      }
      return at;
    }),
    close: () => page.unroute("**/api/v1/**", respond),
  };
}

// A bulk cancel takes people off the roster batch by batch: a count that lost a digit moved its own first character and
// everything after it, and the refresh offer made the foot 6 px higher while it showed.
test("the roster's counts and its foot stay where they are while its people leave", async () => {
  let listed = 1029, counted = 1029;
  const { foot, settled, starts, close } = await openCounts(() => ({ listed, counted }));
  try {
    await settled(1029);
    await settleFonts(page);
    const before = await starts(), box = await foot.boundingBox();
    // Six tiles above the list, four counts in the rail, one over the list, five at its foot, one in the strip.
    expect(before.filter(line => line.includes("#"))).toHaveLength(17);
    for (const left of [969, 69, 9]) {
      listed = counted = left;
      await page.evaluate(() => (window as unknown as { rereadRoster: () => void }).rereadRoster());
      await settled(left);
      expect(await starts(), `${left} left`).toEqual(before);
      expect(await foot.boundingBox(), `foot, ${left} left`).toEqual(box);
    }
    // Someone else left since the list was read: the foot offers to read it again.
    counted = 8;
    await page.evaluate(() => (window as unknown as { rereadRoster: () => void }).rereadRoster());
    await dom(foot.getByRole("button", { name: t("roster.changed"), exact: true })).toBeVisible();
    expect(await foot.boundingBox(), "foot with the refresh offer").toEqual(box);
  } finally {
    await close();
  }
}, WHOLE_PAGE);

// The room a count keeps is for the people it counts: seven on leave stand where they did before the 1,029 were shown.
test("a filter's counts take no room from the filter shown before it", async () => {
  const of = (url: URL) => (url.searchParams.getAll("status").join() === "ON_LEAVE" ? 7 : 1029);
  const { settled, starts, close } = await openCounts(url => ({ listed: of(url), counted: of(url) }));
  const onLeave = page.locator("dl").getByRole("button", { name: new RegExp(t("roster.status.ON_LEAVE")) });
  try {
    await settled(1029);
    await settleFonts(page);
    const all = await starts();
    await onLeave.click();
    await settled(7, "ON_LEAVE");
    const seven = await starts();
    await onLeave.click();
    await settled(1029);
    expect(await starts(), "all again").toEqual(all);
    await onLeave.click();
    await settled(7, "ON_LEAVE");
    expect(await starts(), "on leave again").toEqual(seven);
  } finally {
    await close();
  }
}, WHOLE_PAGE);

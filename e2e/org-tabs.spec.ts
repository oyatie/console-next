// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect, test, type Locator, type Page } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { expectAxe, fits } from "./a11y";
import { failure, id, structure } from "./mock/fixtures";
import { mockRoute } from "./mock/route";
import { mockEntityRecord } from "./states/entity-record";
import { routeReady, gotoAndWait } from "./flows";

test.beforeAll(() => loadCatalog("ko"));
const tabNav = (page: Page) => page.getByRole("navigation", { name: t("structure.tabs"), exact: true });
const tabLink = (page: Page, key: "chart" | "entities" | "changes") => tabNav(page).getByRole("link", { name: t(`structure.tab.${key}`), exact: true });
const lane = (page: Page, view: "history") => page.getByRole("navigation", { name: t("orgChange.list.views"), exact: true }).getByRole("link", { name: t(`orgChange.list.view.${view}`), exact: true });
// Compare painted pixels; variable-font shaping can change fractional advances without moving a pixel.
const pixelBox = (locator: Locator) => locator.evaluate(element => {
  const { x, y, width, height } = element.getBoundingClientRect();
  const pixel = (value: number) => Math.round(value * devicePixelRatio) / devicePixelRatio;
  return { x: pixel(x), y: pixel(y), width: pixel(width), height: pixel(height) };
});

async function fixture(page: Page, phase: "OPERATING" | "SETUP" = "OPERATING") {
  const shell = await mockEntityRecord(page, "populated");
  const tree = { ...structure(3), phase };
  tree.entities[0]!.id = shell.entity.id;
  tree.entities[0]!.children[0]!.id = shell.entity.workplaces[0]!.id;
  await mockRoute(page, "get", "/api/v1/org-structure", { status: 200, json: tree });
  await mockRoute(page, "get", "/api/v1/legal-entities", { status: 200, json: { items: [shell.entity] } });
  await mockRoute(page, "get", "/api/v1/entity-identifier-corrections", { status: 200, json: { items: [], next_offset: null } });
  await page.route("**/api/v1/entity-identifier-corrections/X", route => route.fulfill({ status: 404, json: failure("not_found") }));
  await mockRoute(page, "get", "/api/v1/org-structure/batches", { status: 200, json: { items: [] } });
  await mockRoute(page, "get", "/api/v1/entity-setup/batches", { status: 200, json: { items: [] } });
  return shell;
}

const redirects = [
  ["/org/entities?add=true#entities-title", "entities", { tab: "entities", add: "true" }, "#entities-title"],
  ["/org/entities?correction=X#identifier-corrections", "entities", { tab: "entities", correction: "X" }, "#identifier-corrections"],
  ["/org/entities?bulk=paste", "entities", { tab: "entities", bulk: "paste" }, ""],
  ["/org/entities?as_of=2026-10-01&known_at=2026-10-02T00%3A00%3A00Z", "entities", { tab: "entities", as_of: "2026-10-01", known_at: "2026-10-02T00:00:00Z" }, ""],
  ["/org/entities/bulk?mode=import", "entities", { tab: "entities", bulk: "import" }, ""],
  ["/setup/company-names", "entities", { tab: "entities" }, ""],
  ["/org/changes?view=approval&effective_from=2026-10-01&effective_to=2026-10-31#changes", "changes", { tab: "changes", filter: "approval", effective_from: "2026-10-01", effective_to: "2026-10-31" }, "#changes"],
  ["/org/history", "changes", { tab: "changes", filter: "history" }, ""],
  ["/org/history?as_of=2026-10-01#history", "changes", { as_of: "2026-10-01", tab: "changes", filter: "history" }, "#history"],
] as const;

for (const [path, tab, search, hash] of redirects) test(`legacy ${path} reaches its view`, async ({ page }) => {
  await fixture(page);
  await gotoAndWait(page, path);
  await expect(tabLink(page, tab)).toHaveAttribute("aria-current", "page");
  const url = new URL(page.url());
  expect(url.pathname).toBe("/org");
  expect(Object.fromEntries(url.searchParams)).toEqual(search);
  expect(url.hash).toBe(hash);
  if ("filter" in search && search.filter === "history") await expect(lane(page, "history")).toHaveAttribute("aria-current", "page");
  if ("add" in search) {
    await expect(page.locator("#entities-title")).toHaveAttribute("tabindex", "-1");
    await expect(page.getByRole("dialog")).toBeVisible();
  }
});

test("redirect and tab switches replace history; other tabs' controls are dropped", async ({ page }) => {
  await fixture(page);
  await page.goto("/");
  await routeReady(page);
  await gotoAndWait(page, "/org/entities");
  await expect(tabLink(page, "entities")).toHaveAttribute("aria-current", "page");
  await page.goBack();
  await expect(page).toHaveURL(/\/$/);
  await page.goto("/org?tab=entities&correction=X&as_of=2026-10-01&known_at=2026-10-02T00%3A00%3A00Z");
  for (const key of ["changes", "chart", "entities"] as const) {
    await tabLink(page, key).click();
    await expect(tabLink(page, key)).toHaveAttribute("aria-current", "page");
    const search = new URL(page.url()).searchParams;
    expect(search.get("as_of")).toBe("2026-10-01");
    expect(search.get("known_at")).toBe("2026-10-02T00:00:00Z");
    expect(search.has("correction")).toBe(false);
    expect(search.has("view")).toBe(false);
    expect(search.has("filter")).toBe(false);
  }
  await page.goBack();
  await expect(page).toHaveURL(/\/$/);
});

test("an unknown tab uses the chart; a no-grant legacy reader gets one refusal", async ({ page }) => {
  await fixture(page);
  await gotoAndWait(page, "/org?tab=x");
  await expect(tabLink(page, "chart")).toHaveAttribute("aria-current", "page");
  await routeReady(page);
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { account_id: id(1), is_ops: false, phase: "SETUP", as_of: "2026-10-27T00:00:00Z", entries: [] } });
  await gotoAndWait(page, "/org/entities");
  await expect(page.getByRole("region", { name: t("common.denied.title.plain"), exact: true })).toHaveCount(1);
  await expect(page).toHaveURL(/\/org\?tab=entities$/);
});

test("record and creation deep links keep their existing screens", async ({ page }) => {
  await fixture(page);
  const paths = [
    `/org/changes/${id(3000)}?unsent=1`,
    `/org/entities/${id(4100)}?tab=workplaces&wp=${id(4102)}`,
    "/org/entities/new?kind=CORPORATION",
  ];
  for (const path of paths) {
    await page.goto(path);
    await routeReady(page);
    expect(new URL(page.url()).pathname).toBe(path.split("?")[0]);
    await expect(tabNav(page)).toHaveCount(0);
    await expect(page.getByRole("main").getByRole("heading", { level: 1 })).toHaveCount(1);
  }
  await mockRoute(page, "get", "/api/v1/access/me", { status: 200, json: { account_id: id(1), is_ops: true, phase: "SETUP", as_of: "2026-10-27T00:00:00Z", entries: [] } });
  await gotoAndWait(page, `/org/entities/${id(4100)}/workplaces/new`);
  await expect(page).toHaveURL(new RegExp(`/org\\?sel=${id(4100)}&act=wp-create$`));
  await expect(page.getByRole("dialog")).toBeVisible();
});

// The chart's tools reach the page head with the chart's code, after the head has painted: on a phone the head keeps
// the size it painted with, so the chart under it (and a setup phase line) never drops when they land. A tenant in
// setup draws them without the operating chip.
for (const phase of ["OPERATING", "SETUP"] as const) test(`on a phone the chart tab's head keeps its size while the chart's code arrives (${phase})`, async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await fixture(page, phase);
  let release!: () => void;
  const held = new Promise<void>(resolve => { release = resolve; });
  const chart = /\/org-screen[.-]/;
  await page.route(url => chart.test(url.pathname), async route => { await held; await route.fallback(); });
  const head = page.locator("header").filter({ has: page.locator("#structure-title") });
  const views = page.getByRole("group", { name: t("structure.views"), exact: true });
  try {
    const asked = page.waitForRequest(request => chart.test(new URL(request.url()).pathname));
    // The page's load event can wait for the file held here.
    await page.goto("/org", { waitUntil: "domcontentloaded" });
    await expect(tabNav(page)).toBeVisible();
    await asked;
    await expect(views).toHaveCount(0);
    const painted = await pixelBox(head);
    release();
    await routeReady(page);
    await expect(views).toBeVisible();
    expect(await pixelBox(head)).toEqual(painted);
  } finally { release(); }
});

// A chosen box's toolbar is where the user aims next: Find closing (its crumbs and its status leave, room opens around
// the toolbar) must not move it under the pointer.
test("a chosen box's toolbar holds when Find closes (console)", async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 });
  await fixture(page);
  await page.goto("/org");
  await routeReady(page);
  await expect(page.locator("html")).toHaveAttribute("data-experience", "console");
  const find = page.getByRole("searchbox", { name: t("structure.find.label"), exact: true });
  await find.fill("본사");
  await find.press("Enter");
  const hq = page.getByRole("region", { name: t("structure.chart.label"), exact: true }).getByRole("treeitem", { name: /^본사,/ });
  await expect(hq).toHaveAttribute("data-s", /\bnow\b/);
  await hq.getByText("본사", { exact: true }).first().click();
  const tools = page.getByRole("toolbar", { name: t("structure.tools.label", { name: "본사" }), exact: true });
  await expect(tools).toHaveAttribute("data-ready", "true");
  const frames = (count: number) => page.evaluate(n => new Promise(done => { const next = () => (--n ? requestAnimationFrame(next) : done(null)); requestAnimationFrame(next); }), count);
  // The click also opens the box's side panel, which narrows the canvas; a bottom bar that wraps then is measured a
  // frame later and the toolbar is placed again. Wait that out (ten frames alike) before Find closes.
  await expect(page.getByRole("complementary", { name: "본사", exact: true })).toBeVisible();
  const placed = await tools.evaluate(el => new Promise<string>(done => {
    let last = "", alike = 0;
    const tick = () => {
      const { x, y, width, height } = el.getBoundingClientRect();
      const now = `${x},${y},${width}x${height},${el.isConnected}`;
      alike = now === last ? alike + 1 : 0;
      last = now;
      if (alike >= 10) done(now); else requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  }));
  // Every frame from the key press on, while the find's bars and status leave and the canvas measures what is left.
  await tools.evaluate(el => {
    const seen: string[] = [];
    (window as typeof window & { toolsSeen: string[] }).toolsSeen = seen;
    const tick = () => { const { x, y, width, height } = el.getBoundingClientRect(); seen.push(`${x},${y},${width}x${height},${el.isConnected}`); requestAnimationFrame(tick); };
    requestAnimationFrame(tick);
  });
  await find.press("Escape");
  await expect(find).toHaveValue("");
  await frames(30);
  const seen = await page.evaluate(() => (window as typeof window & { toolsSeen: string[] }).toolsSeen);
  expect(seen.length).toBeGreaterThan(20);
  expect(new Set(seen), "the toolbar's box in every frame after Escape").toEqual(new Set([placed]));
});

for (const width of [1440, 390]) for (const theme of ["light", "dark"]) test(`stable page head and accessible panels at ${width} ${theme}`, async ({ page }) => {
  await page.setViewportSize({ width, height: 900 });
  await page.addInitScript(theme => localStorage.setItem("console.theme", theme), theme);
  await fixture(page);
  await page.goto("/org");
  await routeReady(page);
  await page.evaluate(async () => {
    await document.fonts.ready;
    await new Promise(requestAnimationFrame);
    await new Promise(requestAnimationFrame);
  });
  const boxes = async () => ({ head: await pixelBox(page.locator("#structure-title")), nav: await pixelBox(tabNav(page)) });
  const initial = await boxes();
  await page.evaluate(() => {
    const state = window as typeof window & { orgTabCls: number | null };
    state.orgTabCls = null;
    if (!PerformanceObserver.supportedEntryTypes.includes("layout-shift")) return;
    state.orgTabCls = 0;
    new PerformanceObserver(list => {
      for (const entry of list.getEntries() as (PerformanceEntry & { value: number; hadRecentInput: boolean })[]) if (!entry.hadRecentInput) state.orgTabCls! += entry.value;
    }).observe({ type: "layout-shift" });
  });
  for (const key of ["entities", "changes", "chart"] as const) {
    let release!: () => void;
    const held = new Promise<void>(resolve => { release = resolve; });
    const read = key === "entities" ? "/api/v1/legal-entities" : key === "changes" ? "/api/v1/org-changes" : "/api/v1/org-structure";
    await page.route(url => url.pathname === read, async route => { await held; await route.fallback(); });
    try {
      await tabLink(page, key).click();
      await expect(tabLink(page, key)).toHaveAttribute("aria-current", "page");
      expect(await boxes()).toEqual(initial);
      release();
      await routeReady(page);
      expect(await boxes()).toEqual(initial);
      await expect(page.getByRole("main").getByRole("heading", { level: 1 })).toHaveCount(1);
      await fits(page, `org/${key}/${width}/${theme}`);
      if (key === "chart" && width === 390) {
        const screenshot = test.info().outputPath("org-chart-mobile.png");
        await page.screenshot({ fullPage: true, path: screenshot });
        await test.info().attach("org-chart-mobile", { path: screenshot, contentType: "image/png" });
        await expect(page.locator("header [data-phase-band]")).toHaveCount(0);
        const canvas = await page.getByRole("region", { name: t("structure.chart.label"), exact: true }).boundingBox();
        // The Console canvas runs edge to edge of the page's column (the visually hidden title keeps the head's inset).
        const column = await page.getByRole("main").evaluate(main => main.getBoundingClientRect().left + parseFloat(getComputedStyle(main).paddingLeft));
        expect(Math.round(canvas!.x), "the canvas starts at the page column's edge").toBe(Math.round(column));
        expect(canvas!.x + canvas!.width).toBeLessThanOrEqual(width);
        const root = await page.getByRole("region", { name: t("structure.chart.label"), exact: true }).getByRole("treeitem").first().boundingBox();
        expect(root!.x, "the chart's leading label starts inside the canvas").toBeGreaterThanOrEqual(canvas!.x);
      }
      await expectAxe(page, `org/${key}/${width}/${theme}`);
    } finally { release(); }
  }
  await tabLink(page, "changes").click();
  await lane(page, "history").click();
  await routeReady(page);
  expect(await boxes()).toEqual(initial);
  await expectAxe(page, `org/history/${width}/${theme}`);
  const cls = await page.evaluate(() => (window as typeof window & { orgTabCls: number | null }).orgTabCls);
  await test.info().attach("org-tab-layout", { body: JSON.stringify({ width, theme, cls, boxes: initial }), contentType: "application/json" });
  if (cls !== null) expect(cls).toBeLessThanOrEqual(0.01);
  else test.info().annotations.push({ type: "CLS", description: "Layout Instability API unavailable; bounding boxes checked across every panel." });
});

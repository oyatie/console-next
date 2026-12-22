// SPDX-License-Identifier: LicenseRef-Proprietary
import { AxeBuilder } from "@axe-core/playwright";
import { afterAll, beforeAll, expect, test } from "vitest";
import { expect as element } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";
import { SINGLE_KEYS_KEY } from "../../lib/prefs";

let mounted: MountedGallery;
let late: MountedGallery;

beforeAll(async () => {
  await loadCatalog("ko");
  // The bar as a cold route draws it: the reader's own read (tenant, person) and the menu answer after it is drawn.
  late = await mountBrowserModule({
    slug: "console-top-bar-late-inputs",
    readySelector: "#console-top-account",
    viewport: { width: 1280, height: 800 },
    moduleCode: `
      import { createElement as h, useEffect, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog, t } from '@console/i18n';
      import { ConsoleTopBar } from '/apps/web/src/shell/console/console-top-bar.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      const links = [['/', 'shell.link.todo', true], ['/people/requests', 'shell.link.requests'], ['/approvals', 'shell.link.approvals', true],
        ['/org', 'shell.link.org'], ['/team', 'shell.link.team'], ['/people', 'shell.link.people'], ['/attendance', 'shell.link.attendance'],
        ['/payroll', 'shell.link.payroll'], ['/statutory', 'shell.link.statutory'], ['/access', 'shell.link.access'], ['/audit', 'shell.link.audit'],
        ['/settings/mail', 'mailSettings.title'], ['/settings', 'shell.link.settings']];
      const menu = links.map(([href, label, reserveCount]) => ({ id: href, href, label: t(label), reserveCount }));
      function Bar() {
        const [props, setProps] = useState({ profilePending: true, navigationState: 'loading', menu: false, displayName: 'Dana', currentModuleTo: '/people' });
        useEffect(() => { window.setBar = next => setProps(prev => ({ ...prev, ...next })); }, []);
        return h(ConsoleTopBar, { platform: false, restoring: false, defaultHref: '/', navigationNotice: null, onNavigate: () => {}, onSearch: () => {},
          ...props, navItems: props.menu ? menu : [] });
      }
      const rootRoute = createRootRoute({ component: Bar });
      const router = createRouter({ routeTree: rootRoute, history: createMemoryHistory({ initialEntries: ['/people'] }) });
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router })));
    `,
  });
  mounted = await mountBrowserModule({
    slug: "console-top-bar-single-keys",
    readySelector: 'header[data-surface="chrome"] button[aria-keyshortcuts]',
    viewport: { width: 1440, height: 900 },
    // The top bar and the device's single-key switch, both on screen, as on the account page.
    moduleCode: `
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { loadCatalog } from '@console/i18n';
      import { ConsoleTopBar } from '/apps/web/src/shell/console/console-top-bar.tsx';
      import { SingleKeysCheck } from '/apps/web/src/shell/frame/single-keys-check.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      const rootRoute = createRootRoute({ component: () => h('div', null,
        h(ConsoleTopBar, { platform: false, restoring: false, defaultHref: '/', navigationState: 'ready', navigationNotice: null,
          navItems: [], displayName: 'Dana Kim · HR Manager', onNavigate: () => {}, onSearch: () => {} }),
        h('main', null, h(SingleKeysCheck))) });
      const router = createRouter({ routeTree: rootRoute, history: createMemoryHistory({ initialEntries: ['/'] }) });
      createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router })));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
  await late?.close();
});

type Edges = [left: number, top: number, right: number, bottom: number];

/**
 * Applies a late input to the bar and samples every bar control each frame until it settles. A control is keyed by
 * what it is, not where it is: the brand, the search, the account, and each module link (or the overflow) by its href.
 */
async function landing(change: Record<string, unknown>) {
  return late.page.evaluate(async next => {
    const bar = document.querySelector('header[data-surface="chrome"]')!;
    const key = (el: Element) => el.closest("nav") ? `nav ${el.getAttribute("href") ?? "more"}`
      : el.id === "console-scope-switcher" ? "scope"
      : el.id === "console-notifications-bell" ? "notifications"
      : el.matches("[aria-keyshortcuts]") ? "search" : el.id === "console-top-account" || el.getAttribute("href") === "/account" ? "account" : "brand";
    const measure = () => Object.fromEntries([...bar.querySelectorAll("a[href], button")].filter(el => el.getClientRects().length > 0).map(el => {
      const r = el.getBoundingClientRect();
      return [key(el), [r.left, r.top, r.right, r.bottom].map(Math.round)];
    }));
    const frames = [measure()];
    (window as unknown as { setBar: (p: unknown) => void }).setBar(next);
    const end = performance.now() + 600;
    while (performance.now() < end) {
      await new Promise(resolve => requestAnimationFrame(resolve));
      frames.push(measure());
    }
    return frames as Record<string, Edges>[];
  }, change);
}

/**
 * Each control's moves across the frames, every edge compared. A control named in `grows` had its own text land and
 * is held only to the edges it grows from: the brand to its start, the account to its end.
 */
function moves(frames: Record<string, Edges>[], grows: readonly ("brand" | "account")[] = []) {
  const held: Record<string, (e: Edges) => number[]> = { brand: ([left, top]) => [left, top], account: ([, top, right]) => [top, right] };
  const first: Record<string, number[]> = {};
  const moved = new Set<string>();
  for (const frame of frames) {
    for (const [name, edges] of Object.entries(frame)) {
      const at = grows.includes(name as "brand") ? held[name]!(edges) : edges;
      first[name] ??= at;
      if (at.join() !== first[name]!.join()) moved.add(`${name}: ${first[name]!.join()} → ${at.join()}`);
    }
  }
  return [...moved];
}

test("no bar control moves as the tenant, the person and the menu land after the bar is drawn", async () => {
  const { page } = late;
  await page.evaluate(() => { document.documentElement.dataset.theme = "light"; });
  // The menu answers first: thirteen modules, more than fit at 1280px. The landmark stays for a cold route's reader.
  expect(moves(await landing({ navigationState: "ready", menu: true }))).toEqual([]);
  await element(page.getByRole("navigation", { name: t("shell.nav"), exact: true })).toBeVisible();
  // The reader's own read answers: the tenant's name and phase and the person's unit and position, together. The
  // links, the overflow and the search then draw where they stay.
  expect(moves(await landing({ profilePending: false, tenantName: "Saeon Group Co., Ltd.", tenantPhase: "SETUP", displayName: "Dana · People Ops associate" }), ["brand", "account"])).toEqual([]);
  await element(page.getByRole("button", { name: t("shell.nav.more") })).toBeVisible();
  // A short name takes its own width and no more: the room a floor would hold is the menu's, which the boards draw
  // whole at 1440. Optional faces never change a drawn name's face, so the box needs no reserve for one.
  await landing({ displayName: "Dana Kim" });
  expect(await page.locator("#console-top-account > bdi").evaluate(name => {
    const text = document.createRange();
    text.selectNodeContents(name);
    return Math.abs(name.getBoundingClientRect().width - text.getBoundingClientRect().width);
  })).toBeLessThan(1);
  // A module in the overflow becomes current: it joins the bar in place of others, and the overflow stays where it was.
  const frames = await landing({ currentModuleTo: "/settings" });
  expect(moves(frames.map(frame => Object.fromEntries(Object.entries(frame).filter(([name]) => !name.startsWith("nav /")))))).toEqual([]);
  expect(frames.at(-1)!["nav /settings"]).toBeDefined();
});

test("a short name keeps the account's box, and the search its place, as the account menu's code lands", async () => {
  const { page } = late;
  let release = () => {};
  const held = new Promise<void>(done => { release = done; });
  await page.route(/\/console-account-menu\.tsx/, async route => { await held; await route.continue(); });
  try {
    await page.reload();
    const boxes = () => page.evaluate(() => [document.querySelector('header[data-surface="chrome"] [aria-keyshortcuts]')!,
      document.querySelector('header[data-surface="chrome"] a[href="/account"], #console-top-account')!]
      .map(el => { const r = el.getBoundingClientRect(); return [r.left, r.right].map(Math.round); }));
    await page.waitForFunction(() => "setBar" in window);
    await page.evaluate(() => (window as unknown as { setBar: (p: unknown) => void }).setBar({ profilePending: false, navigationState: "ready", menu: true, displayName: "Dana" }));
    await element(page.locator('header[data-surface="chrome"] [aria-keyshortcuts]')).toBeVisible();
    await element(page.locator('header[data-surface="chrome"] a[href="/account"]')).toBeVisible();
    // A web font that lands late swaps in and moves the date and the search: measure only once the bar's fonts are in.
    await page.evaluate(() => document.fonts.ready);
    const fallback = await boxes();
    release();
    await element(page.locator("#console-top-account")).toBeVisible();
    expect(await boxes()).toEqual(fallback);
  } finally {
    release();
    await page.unroute(/\/console-account-menu\.tsx/);
  }
});

test("narrowed to a phone, the bar still drawn until the phone bar replaces it reserves no box for the person's name, so a short one never pushes it past the page", async () => {
  const { page } = late;
  const sideways = async () => {
    await page.setViewportSize({ width: 390, height: 844 });
    const overflow = await page.evaluate(() => document.scrollingElement!.scrollWidth - innerWidth);
    await page.setViewportSize({ width: 1280, height: 800 });
    return overflow;
  };
  let release = () => {};
  const held = new Promise<void>(done => { release = done; });
  await page.route(/\/console-account-menu\.tsx/, async route => { await held; await route.continue(); });
  try {
    await page.reload();
    await page.waitForFunction(() => "setBar" in window);
    // A cold route whose module read failed: the bar keeps only what it can draw without it, first with the account's
    // own fallback link, then with the account menu.
    await page.evaluate(() => (window as unknown as { setBar: (p: unknown) => void }).setBar({ profilePending: false, navigationState: "ready",
      menu: false, tenantName: "Saeon Works", tenantPhase: "OPERATING", displayName: "Dana" }));
    await element(page.locator('header[data-surface="chrome"] a[href="/account"]')).toBeVisible();
    expect(await sideways()).toBe(0);
    release();
    await element(page.locator("#console-top-account")).toBeVisible();
    expect(await sideways()).toBe(0);
  } finally {
    release();
    await page.unroute(/\/console-account-menu\.tsx/);
    await page.setViewportSize({ width: 1280, height: 800 });
  }
});

/** Each part of the bar by its look, with where it sits: a part drawn earlier keeps its look and its place. */
const parts = (page: MountedGallery["page"]) => page.locator('header[data-surface="chrome"]').evaluate(bar => Object.fromEntries([...bar.children]
  .map(el => [el.className || el.tagName, el.getBoundingClientRect()] as const).filter(([, r]) => r.width > 0)
  .map(([key, r]) => [key, `${Math.round(r.x)},${Math.round(r.y)}`])));
const kept = (before: Record<string, string>, after: Record<string, string>) => Object.fromEntries(Object.keys(before).map(key => [key, after[key] ?? "gone"]));

test("with the scope switcher released, its place keeps one box while the reader's read and the switcher's code are out", async () => {
  const { page } = late;
  let release = () => {};
  let held = Promise.resolve();
  await page.route("**/api/v1/release-toggles", route => route.fulfill({ json: { enabled: ["entity-scope-switcher"] } }));
  await page.route(/\/console-scope-switcher\.tsx/, async route => { await held; await route.continue(); });
  try {
    for (const width of [1440, 1100]) {
      held = new Promise<void>(done => { release = done; });
      await page.setViewportSize({ width, height: 800 });
      await page.reload();
      await page.waitForFunction(() => "setBar" in window);
      await page.evaluate(() => (window as unknown as { setBar: (p: unknown) => void }).setBar({ navigationState: "ready", menu: true }));
      await page.evaluate(() => document.fonts.ready);
      const before = await parts(page);
      // The reader's own read lands while the switcher's code is still out, then the code lands.
      await page.evaluate(() => (window as unknown as { setBar: (p: unknown) => void }).setBar({ profilePending: false }));
      await element(page.getByRole("button", { name: t("shell.jumpLabel") })).toBeVisible();
      expect(kept(before, await parts(page)), `${width}: code out`).toEqual(before);
      release();
      await element(page.locator("#console-scope-switcher")).toBeAttached();
      expect(kept(before, await parts(page)), `${width}: drawn`).toEqual(before);
    }
  } finally {
    release();
    await page.unroute(/\/console-scope-switcher\.tsx/);
    await page.unroute("**/api/v1/release-toggles");
    await page.setViewportSize({ width: 1280, height: 800 });
  }
});

test("with the scope switcher released, a grant narrower than the tenant still names its places, not every legal entity", async () => {
  const { page } = late;
  await page.route("**/api/v1/release-toggles", route => route.fulfill({ json: { enabled: ["entity-scope-switcher"] } }));
  try {
    await page.reload();
    await page.waitForFunction(() => "setBar" in window);
    await page.evaluate(() => (window as unknown as { setBar: (p: unknown) => void }).setBar({ profilePending: false, navigationState: "ready", menu: true, scopeLabel: "Example Works" }));
    const bar = page.locator('header[data-surface="chrome"]');
    await element(bar.getByText("Example Works", { exact: true })).toBeVisible();
    await element(bar.getByText(t("shell.scope.allEntities"), { exact: true })).toHaveCount(0);
  } finally {
    await page.unroute("**/api/v1/release-toggles");
  }
});

test("the brand is an 18px mark drawn on the bar itself, its strokes in the bar's ink and its square in amber", async () => {
  const { page } = mounted;
  await page.evaluate(() => { document.documentElement.dataset.theme = "light"; });
  const mark = await page.locator('header[data-surface="chrome"] a[href="/"] svg').evaluate(svg => {
    const tiles: string[] = [];
    for (let el: Element | null = svg; el && el.tagName !== "HEADER"; el = el.parentElement) {
      const s = getComputedStyle(el);
      if (s.backgroundColor !== "rgba(0, 0, 0, 0)" || s.borderTopWidth !== "0px" || s.outlineStyle !== "none") tiles.push(el.tagName);
    }
    const box = svg.getBoundingClientRect();
    const shapes = [...svg.querySelectorAll("rect, path")].map(shape => getComputedStyle(shape));
    return {
      size: [box.width, box.height], tiles,
      strokes: [...new Set(shapes.filter(s => s.stroke !== "none").map(s => s.stroke))],
      fills: [...new Set(shapes.filter(s => s.fill !== "none").map(s => s.fill))],
    };
  });
  expect(mark).toEqual({ size: [18, 18], tiles: [], strokes: ["rgb(238, 242, 246)"], fills: ["rgb(245, 189, 79)"] });
});

test("the search button is named by the shared search label and its visible words, and describes what it finds", async () => {
  const { page } = mounted;
  const search = page.getByRole("button", { name: t("shell.jumpLabel") });
  await element(search).toHaveAccessibleName(`${t("shell.jumpLabel")} ${t("shell.searchHint")}`);
  await element(search).toHaveAccessibleDescription(t("shell.jump"));
  // A label locator for a searchable thing (a registration number field, say) must not land on the search button.
  await element(page.getByLabel(t("shell.jump"))).toHaveCount(0);
  // The shared label is heard, not shown: the box draws the search hint alone.
  const label = await search.getByText(t("shell.jumpLabel"), { exact: true }).boundingBox();
  expect(label!.width).toBeLessThanOrEqual(1);
});

test("the search button's / follows the single-key switch at once, in this tab and from another", async () => {
  const { page } = mounted;
  const search = page.getByRole("button", { name: `${t("shell.jumpLabel")} ${t("shell.searchHint")}`, exact: true });
  const hint = search.locator("kbd");
  const toggle = page.getByRole("switch", { name: t("account.singleKeys") });

  await element(search).toHaveAttribute("aria-keyshortcuts", "Meta+K Control+K /");
  await element(hint).toHaveCount(1);

  // Off here: the button stops announcing the key and stops showing it.
  await toggle.click();
  await element(toggle).not.toBeChecked();
  await element(search).toHaveAttribute("aria-keyshortcuts", "Meta+K Control+K");
  await element(hint).toHaveCount(0);

  // On from another tab: storage changes there reach this one as a storage event.
  await page.evaluate(key => {
    localStorage.removeItem(key);
    window.dispatchEvent(new StorageEvent("storage", { key, oldValue: "off", newValue: null, storageArea: localStorage }));
  }, SINGLE_KEYS_KEY);
  await element(search).toHaveAttribute("aria-keyshortcuts", "Meta+K Control+K /");
  await element(hint).toHaveCount(1);
  await element(toggle).toBeChecked();
});

test("every bar control named apart from its text still says its visible text, so a spoken label reaches it", async () => {
  const { page } = mounted;
  // The account menu draws in place of its link once its code has loaded; both are checked.
  await page.locator("#console-top-account").waitFor();
  for (const theme of ["light", "dark"]) {
    await page.evaluate(value => { document.documentElement.dataset.theme = value; }, theme);
    const scan = await new AxeBuilder({ page }).include('header[data-surface="chrome"]').withRules(["label-content-name-mismatch", "button-name", "link-name"]).analyze();
    expect(scan.violations.map(v => `${v.id}: ${v.nodes.map(n => n.html).join(" | ")}`), theme).toEqual([]);
  }
  // The search opens the palette, a dialog.
  await element(page.getByRole("button", { name: t("shell.jumpLabel") })).toHaveAttribute("aria-haspopup", "dialog");
  await element(page.locator("#console-top-account")).toHaveAccessibleName("Dana Kim · HR Manager");
});

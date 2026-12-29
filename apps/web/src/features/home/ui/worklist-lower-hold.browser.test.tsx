// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;
let baseUrl: string;

beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "worklist-lower-hold-browser-test",
    viewport: { width: 1440, height: 900 },
    readySelector: "#root",
    moduleCode: `
      import React from 'react';
      import { createRoot } from 'react-dom/client';
      import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
      import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { i18n, loadCatalog } from '@console/i18n';
      import { Home } from '/apps/web/src/features/home/Home.tsx';
      import { InboxPage } from '/apps/web/src/features/home/ui/inbox-page.tsx';
      import '/apps/web/src/app.css';

      // #home, #inbox, or #inbox?tab=… for a link straight to one of the inbox's views.
      const [mode, query] = location.hash.slice(1).split('?');
      if (mode === 'home' || mode === 'inbox') {
        await loadCatalog('en');
        i18n.set('en');
        document.documentElement.lang = 'en';
        document.documentElement.dataset.experience = 'console';
        // The app's boot never swaps a face into a drawn screen; this server's faces load before the first render, or one
        // landing later moves the lower pane by the difference in line height.
        await Promise.allSettled([...document.fonts].map(face => face.load()));
        // Every frame, the deadline strip's place, the first row's place and the lower pane's place, each time one changes.
        window.__frames = [];
        let last = '';
        const place = el => el ? [Math.round(el.getBoundingClientRect().top), Math.round(el.getBoundingClientRect().height)].join(':') : '';
        const lowerPane = () => document.querySelector('[data-pane-grid] > div:has(> div + div)')?.lastElementChild;
        const tick = () => {
          const key = place(document.querySelector('[data-deadline-strip]')) + '|' + place(document.querySelector('[role="grid"] tbody tr')) + '|' + place(lowerPane());
          if (key !== last) window.__frames.push({ at: performance.now(), key });
          last = key;
          requestAnimationFrame(tick);
        };
        requestAnimationFrame(tick);
        window.__shifts = [];
        if (PerformanceObserver.supportedEntryTypes.includes('layout-shift')) {
          new PerformanceObserver(list => {
            for (const entry of list.getEntries()) if (!entry.hadRecentInput) window.__shifts.push({ at: entry.startTime, value: entry.value });
          }).observe({ type: 'layout-shift', buffered: true });
        }
        // On the inbox, a read nobody shows is dropped at once, as after the cache's idle time: the way back to the
        // to-do list then starts from the chip's rows as its placeholder.
        const client = new QueryClient({ defaultOptions: { queries: { retry: false, ...(mode === 'inbox' ? { gcTime: 0 } : {}) } } });
        const root = createRootRoute();
        const router = createRouter({
          routeTree: root.addChildren([
            createRoute({ getParentRoute: () => root, path: '/', component: () => React.createElement(Home, { canOrgStructure: true }) }),
            createRoute({ getParentRoute: () => root, path: '/inbox', component: () => React.createElement(InboxPage, { canOrgStructure: true }) }),
          ]),
          history: createMemoryHistory({ initialEntries: [mode === 'home' ? '/' : query ? '/inbox?' + query : '/inbox'] }),
        });
        // The shell's frame: a viewport-high column with no bars around it, so the lower pane sits on its foot.
        createRoot(document.getElementById('root')).render(React.createElement('div', { style: { display: 'flex', flexDirection: 'column', height: '100vh', '--frame-top': '0px', '--frame-bottom': '0px' } },
          React.createElement(QueryClientProvider, { client }, React.createElement(RouterProvider, { router }))));
      }
    `,
  });
  baseUrl = mounted.page.url().split("#")[0]!;
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

const item = (id: string, due: string, days: number) => ({
  id, kind: "insurance_filing", lane: "turn", title: `Filing ${id}`, ref: id, urg: "wait", due, due_basis: "statutory", dueTone: "neutral",
  done: false, days_remaining: days, links: [{ kind: "statutory", id }],
});
const inbox = {
  items: [item("INS-1", "2026-11-12T09:00:00+09:00", 2), item("INS-2", "2026-11-20T09:00:00+09:00", 10)],
  total: 2, total_is_exact: true, next_cursor: null, unavailable: [], available_filters: ["turn", "scheduled"],
  attention_filters: [{ key: "all", total: 2, total_is_exact: true }], counts: { turn: { total: 2, total_is_exact: true } },
  upcoming: [], has_work: true, quick_starts: [], as_of: "2026-11-10T09:00:00+09:00",
};
const access = {
  is_ops: false, decisions: {},
  entries: [{ domain: "hr_basic", level: "view", enforcement: "ENFORCED", scope: { kind: "TENANT", include_descendants: true }, grant_id: "g-1", role_id: "r-1", role_name_ko: "HR", valid_from: "2026-01-01T00:00:00Z", caveats: [] }],
};
const facets = {
  total: 2054, status: [{ value: "ACTIVE", count: 2054 }, { value: "LEAVE", count: 37 }], employment_type: [], legal_entity: [], workplace: [],
  review: { identity_review_required: 0, register_review_required: 546, home_branch_review_required: 0, lifecycle_apply_failed: 0, contract_ended: 0, contract_ending_before: 42 },
};
const scheduled = { ...inbox, items: [], total: 0 };
const structure = {
  tenant_name: "Saeon", phase: "OPERATING", unplaced: [],
  entities: [{ id: "ent-1", kind: "LEGAL_ENTITY", name: "Saeon Precision", version: 1, headcount: 757, direct_headcount: 0, dispatched_headcount: 0, chips: [], children: [] }],
};

test("the worklist's lower pane does not move or resize when the band reads land after the list", async () => {
  const { page } = mounted;
  const held = Promise.withResolvers<void>();
  const reply = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
  await page.route("**/api/v1/**", async route => {
    const url = new URL(route.request().url());
    const path = url.pathname;
    if (path === "/api/v1/employees/facets" || path === "/api/v1/org-structure") await held.promise;
    const body = { "/api/v1/me/action-inbox": url.searchParams.get("filter") === "scheduled" ? scheduled : inbox, "/api/v1/access/me": access, "/api/v1/employees/facets": facets, "/api/v1/org-structure": structure,
      "/api/v1/users/me": { display_name: "Tester", tenant: { name: "Saeon", phase: "OPERATING", go_live_at: "2026-01-01T00:00:00Z" } } }[path];
    await route.fulfill(reply(body ?? { items: [], next_cursor: null }));
  });
  try {
    await page.goto("about:blank");
    await page.goto(`${baseUrl}#home`);
    await page.locator('[role="grid"] tbody tr').first().waitFor();
    await page.waitForTimeout(400);
    const releasedAt = await page.evaluate(() => performance.now());
    held.resolve();
    await page.getByText("Saeon Precision").waitFor();
    await page.waitForTimeout(300);
    const result = await page.evaluate(releasedAt => {
      const w = window as unknown as { __frames: { at: number; key: string }[]; __shifts: { at: number; value: number }[] };
      const strip = document.querySelector("[data-deadline-strip]")!;
      const pane = strip.closest("[data-pane-grid] > div > div")!;
      return {
        paneOnFoot: Math.abs(pane.getBoundingClientRect().bottom - innerHeight) <= 1,
        stripPlaces: [...new Set(w.__frames.map(frame => frame.key.split("|")[0]).filter(Boolean))],
        rowPlaces: [...new Set(w.__frames.map(frame => frame.key.split("|")[1]).filter(Boolean))],
        shiftAfterRelease: w.__shifts.filter(shift => shift.at > releasedAt).reduce((sum, shift) => sum + shift.value, 0),
      };
    }, releasedAt);
    expect(result.paneOnFoot).toBe(true);
    expect(result.stripPlaces).toHaveLength(1);
    expect(result.rowPlaces).toHaveLength(1);
    expect(result.shiftAfterRelease).toBe(0);
  } finally {
    held.resolve();
    await page.unroute("**/api/v1/**");
  }
}, 60_000);

test.each([["LINKED", 1440, 4], ["LINKED", 390, 4], ["UNLINKED", 390, 0], ["refused", 390, 0], ["never", 390, 0]])("an account that handles nobody's work sees its own tasks in one place when who it is (%s) answers last, at %i", async (link, width, pages) => {
  const { page } = mounted;
  await page.setViewportSize({ width, height: 900 });
  const held = Promise.withResolvers<void>();
  await page.route("**/api/v1/**", async route => {
    const path = new URL(route.request().url()).pathname;
    if (path === "/api/v1/users/me") await held.promise;
    const body = { "/api/v1/me/action-inbox": { ...inbox, has_work: false, available_filters: [], attention_filters: [] }, "/api/v1/access/me": { ...access, entries: [] },
      "/api/v1/users/me": { display_name: "Tester", employee_link_status: link, tenant: { name: "Saeon", phase: "OPERATING", go_live_at: "2026-01-01T00:00:00Z" } } }[path];
    await route.fulfill(path === "/api/v1/users/me" && link === "refused" ? { status: 403, json: { code: "forbidden", message: "Refused" } } : { json: body ?? { items: [], next_cursor: null } });
  });
  try {
    const answered = page.waitForResponse("**/api/v1/me/action-inbox**");
    await page.goto("about:blank");
    await page.goto(`${baseUrl}#home`);
    await answered;
    await page.waitForTimeout(400);
    if (link !== "never") held.resolve();
    await page.locator('[role="grid"] tbody tr').first().waitFor();
    await page.waitForTimeout(300);
    const frames = await page.evaluate<{ key: string }[]>("__frames");
    for (const i of [0, 1, 2]) expect(new Set(frames.map(frame => frame.key.split("|")[i]).filter(Boolean)).size, JSON.stringify(frames)).toBe(1);
    expect(await page.locator('a[href="/payslips"], a[href="/leave"], a[href="/me/attendance"], a[href="/account"]').count()).toBe(pages);
  } finally {
    held.resolve();
    await page.setViewportSize({ width: 1440, height: 900 });
    await page.unroute("**/api/v1/**");
  }
}, 60_000);

test("the inbox keeps its lower pane through a chip's empty read and the way back", async () => {
  const { page } = mounted;
  const reply = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
  let turnReads = 0;
  await page.route("**/api/v1/**", async route => {
    const url = new URL(route.request().url());
    // The way back to the to-do list answers late, so the chip's rows stand in for it meanwhile.
    if (url.searchParams.get("filter") === "turn" && ++turnReads > 1) await new Promise(resolve => setTimeout(resolve, 400));
    const body = { "/api/v1/me/action-inbox": url.searchParams.get("filter") === "scheduled" ? scheduled : inbox, "/api/v1/access/me": access,
      "/api/v1/employees/facets": facets, "/api/v1/org-structure": structure,
      "/api/v1/users/me": { display_name: "Tester", tenant: { name: "Saeon", phase: "OPERATING", go_live_at: "2026-01-01T00:00:00Z" } } }[url.pathname];
    await route.fulfill(reply(body ?? { items: [], next_cursor: null }));
  });
  try {
    await page.goto("about:blank");
    await page.goto(`${baseUrl}#inbox`);
    await page.getByText("Saeon Precision").waitFor();
    await page.locator("#inbox-chip-scheduled").click();
    await expect.poll(() => page.locator('[role="grid"] tbody tr').count()).toBe(0);
    await page.locator("#inbox-chip-scheduled").click();
    await expect.poll(() => page.locator('[role="grid"] tbody tr').count()).toBe(2);
    const frames = await page.evaluate(() => (window as unknown as { __frames: { at: number; key: string }[] }).__frames);
    const strips = frames.map(frame => frame.key.split("|")[0]);
    expect(new Set(strips.filter(Boolean)).size, JSON.stringify(frames)).toBe(1);
    expect(strips.slice(strips.findIndex(Boolean)).filter(place => !place), JSON.stringify(frames)).toEqual([]);
  } finally {
    await page.unroute("**/api/v1/**");
  }
}, 60_000);

test("a deadline the open chip leaves out opens in the to-do list", async () => {
  const { page } = mounted;
  const reply = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
  await page.route("**/api/v1/**", async route => {
    const url = new URL(route.request().url());
    const body = { "/api/v1/me/action-inbox": url.searchParams.get("filter") === "scheduled" ? scheduled : inbox, "/api/v1/access/me": access,
      "/api/v1/employees/facets": facets, "/api/v1/org-structure": structure,
      "/api/v1/users/me": { display_name: "Tester", tenant: { name: "Saeon", phase: "OPERATING", go_live_at: "2026-01-01T00:00:00Z" } } }[url.pathname];
    await route.fulfill(reply(body ?? { items: [], next_cursor: null }));
  });
  try {
    await page.goto("about:blank");
    await page.goto(`${baseUrl}#inbox`);
    await page.getByText("Saeon Precision").waitFor();
    await page.locator("#inbox-chip-scheduled").click();
    await expect.poll(() => page.locator('[role="grid"] tbody tr').count()).toBe(0);
    // The strip still draws the to-do list's deadlines: pressing one opens it there, not nothing.
    await page.locator("[data-deadline-strip] button[aria-label*='Filing INS-2']").click();
    await page.locator('[role="grid"] tbody tr[data-id="INS-2"][aria-selected="true"]').waitFor();
    await page.locator('[data-pane="record"]').waitFor();
    expect(await page.locator("#inbox-chip-scheduled").getAttribute("aria-pressed")).toBe("false");
  } finally {
    await page.unroute("**/api/v1/**");
  }
}, 60_000);

test("on Home, a deadline the open segment leaves out opens under all", async () => {
  const { page } = mounted;
  const reply = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
  const all = { ...inbox, attention_filters: [{ key: "all", total: 2, total_is_exact: true }, { key: "today", total: 1, total_is_exact: true }] };
  const today = { ...all, items: inbox.items.slice(0, 1), total: 1 };
  await page.route("**/api/v1/**", async route => {
    const url = new URL(route.request().url());
    const body = { "/api/v1/me/action-inbox": url.searchParams.get("attention") === "today" ? today : all, "/api/v1/access/me": access,
      "/api/v1/employees/facets": facets, "/api/v1/org-structure": structure,
      "/api/v1/users/me": { display_name: "Tester", tenant: { name: "Saeon", phase: "OPERATING", go_live_at: "2026-01-01T00:00:00Z" } } }[url.pathname];
    await route.fulfill(reply(body ?? { items: [], next_cursor: null }));
  });
  try {
    await page.goto("about:blank");
    await page.goto(`${baseUrl}#home`);
    await page.getByText("Saeon Precision").waitFor();
    const segments = page.getByRole("group", { name: "Needs attention" });
    await segments.getByRole("button", { name: /^Today/ }).click();
    await expect.poll(() => page.locator('[role="grid"] tbody tr').count()).toBe(1);
    await page.locator("[data-deadline-strip] button[aria-label*='Filing INS-2']").click();
    await page.locator('[role="grid"] tbody tr[data-id="INS-2"][aria-selected="true"]').waitFor();
    expect(await segments.getByRole("button", { name: /^All/ }).getAttribute("aria-pressed")).toBe("true");
  } finally {
    await page.unroute("**/api/v1/**");
  }
}, 60_000);

test("under a segment, moving onto a folded group's row with a record open keeps the segment", async () => {
  const { page } = mounted;
  const reply = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
  const folded = (id: string) => ({ ...item(id, "2026-11-25T09:00:00+09:00", 15), fold_key: "batch" });
  const rows = [...inbox.items, folded("FOLD-1"), folded("FOLD-2")];
  const all = { ...inbox, items: rows, total: 4, attention_filters: [{ key: "all", total: 4, total_is_exact: true }, { key: "today", total: 3, total_is_exact: true }] };
  const today = { ...all, items: [rows[0], rows[2], rows[3]], total: 3 };
  await page.route("**/api/v1/**", async route => {
    const url = new URL(route.request().url());
    const body = { "/api/v1/me/action-inbox": url.searchParams.get("attention") === "today" ? today : all, "/api/v1/access/me": access,
      "/api/v1/employees/facets": facets, "/api/v1/org-structure": structure,
      "/api/v1/users/me": { display_name: "Tester", tenant: { name: "Saeon", phase: "OPERATING", go_live_at: "2026-01-01T00:00:00Z" } } }[url.pathname];
    await route.fulfill(reply(body ?? { items: [], next_cursor: null }));
  });
  try {
    await page.goto("about:blank");
    await page.goto(`${baseUrl}#home`);
    await page.getByText("Saeon Precision").waitFor();
    const segments = page.getByRole("group", { name: "Needs attention" });
    await segments.getByRole("button", { name: /^Today/ }).click();
    await expect.poll(() => page.locator('[role="grid"] tbody tr').count()).toBe(2);
    await page.locator('[role="grid"] tbody tr[data-id="INS-1"]').click();
    await page.locator('aside[data-pane="record"]').waitFor();
    await page.locator('[role="grid"] tbody tr[data-id="fold:FOLD-1"]').focus();
    await page.waitForTimeout(500);
    expect(await segments.getByRole("button", { name: /^Today/ }).getAttribute("aria-pressed")).toBe("true");
    await page.locator('[role="grid"] tbody tr[data-id="INS-1"][aria-selected="true"]').waitFor();
  } finally {
    await page.unroute("**/api/v1/**");
  }
}, 60_000);

test("a link straight to a chip draws the lower pane once, when the to-do list first answers", async () => {
  const { page } = mounted;
  const reply = (body: unknown) => ({ status: 200, contentType: "application/json", body: JSON.stringify(body) });
  await page.route("**/api/v1/**", async route => {
    const url = new URL(route.request().url());
    if (url.searchParams.get("filter") === "turn") await new Promise(resolve => setTimeout(resolve, 400));
    const body = { "/api/v1/me/action-inbox": url.searchParams.get("filter") === "scheduled" ? scheduled : inbox, "/api/v1/access/me": access,
      "/api/v1/employees/facets": facets, "/api/v1/org-structure": structure,
      "/api/v1/users/me": { display_name: "Tester", tenant: { name: "Saeon", phase: "OPERATING", go_live_at: "2026-01-01T00:00:00Z" } } }[url.pathname];
    await route.fulfill(reply(body ?? { items: [], next_cursor: null }));
  });
  try {
    await page.goto("about:blank");
    await page.goto(`${baseUrl}#inbox?tab=scheduled`);
    await page.locator("#inbox-chip-scheduled[aria-pressed='true']").waitFor();
    await page.waitForTimeout(400);
    await page.locator("#inbox-chip-scheduled").click();
    await expect.poll(() => page.locator('[role="grid"] tbody tr').count()).toBe(2);
    await page.getByText("Saeon Precision").waitFor();
    await page.waitForTimeout(300);
    const frames = await page.evaluate(() => (window as unknown as { __frames: { key: string }[] }).__frames.map(frame => frame.key.split("|")));
    const placesOf = (i: number) => frames.map(frame => frame[i]!);
    // The strip, the first row and the pane each take one place, and none leaves once drawn.
    for (const places of [placesOf(0), placesOf(1), placesOf(2)]) {
      expect(new Set(places.filter(Boolean)).size).toBe(1);
      expect(places.slice(places.findIndex(Boolean)).filter(place => !place)).toEqual([]);
    }
  } finally {
    await page.unroute("**/api/v1/**");
  }
}, 60_000);

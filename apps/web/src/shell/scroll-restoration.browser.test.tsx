// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, expect, test } from "vitest";
import { startHarness } from "../lib/browser-test";

let harness: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  harness = await startHarness("scroll-restoration", `
    import { createElement as h } from 'react';
    import { createRoot } from 'react-dom/client';
    import { QueryClient, QueryClientProvider, useQuery } from '@tanstack/react-query';
    import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider, useRouter } from '@tanstack/react-router';
    import { read } from '/apps/web/src/lib/query.ts';
    import { RouteFrame } from '/apps/web/src/lib/react/route-ready.tsx';
    import { useMainScrollRestoration } from '/apps/web/src/shell/scroll-restoration.ts';
    function Shell() {
      useMainScrollRestoration(useRouter());
      return h('main', { id: 'main', tabIndex: 0, style: { height: 300, overflow: 'auto' } }, h(Outlet));
    }
    function Page({ name }) {
      useQuery({ ...read('/' + name, () => new Promise(done => { window.answer = () => done(name); })), gcTime: 0 });
      return h('div', { 'data-page': name, style: { height: 3000 } }, name);
    }
    const root = createRootRoute({ component: () => h(RouteFrame, null, h(Shell)) });
    window.router = createRouter({ history: createMemoryHistory({ initialEntries: ['/list'] }), routeTree: root.addChildren(
      ['list', 'record'].map(name => createRoute({ getParentRoute: () => root, path: '/' + name, component: () => h(Page, { name }) }))) });
    // The router's own address is in memory, so the page's address follows it for the ready marker.
    window.router.history.subscribe(({ location }) => history.replaceState(null, '', location.href));
    history.replaceState(null, '', '/list');
    createRoot(document.getElementById('root')).render(h(QueryClientProvider, { client: new QueryClient() }, h(RouterProvider, { router: window.router })));
  `);
}, 60_000);
afterAll(async () => { await harness?.close(); });

const top = () => harness.page.locator("#main").evaluate(el => el.scrollTop);
const turnTo = (y: number) => harness.page.locator("#main").evaluate((el, to) => { el.scrollTop = to; }, y);
const go = async (page: string, step: string) => {
  await harness.page.evaluate(step);
  await harness.page.locator(`[data-page="${page}"]`).waitFor();
};
/** Lets the page's read land and waits until the page says that it is complete. */
const land = async () => {
  await harness.page.evaluate("window.answer()");
  await harness.page.locator("[data-route-ready]").waitFor({ state: "attached" });
  await harness.page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
};

beforeEach(async () => {
  await harness.page.goto(harness.url);
  await harness.page.locator('[data-page="list"]').waitFor();
  await land();
  await turnTo(800);
  await go("record", "window.router.navigate({ to: '/record' })");
});

test("a page opens at its top before its reads land, and stays where it was turned to meanwhile", async () => {
  await expect.poll(top).toBe(0);
  await turnTo(500);
  await land();
  expect(await top()).toBe(500);
});

test("Back returns to the place the page was left at", async () => {
  await land();
  await go("list", "window.router.history.back()");
  await land();
  await expect.poll(top).toBe(800);
});

test("Back leaves the page alone once the reader has turned it", async () => {
  await land();
  await go("list", "window.router.history.back()");
  await harness.page.mouse.move(100, 100);
  await harness.page.mouse.wheel(0, 120);
  await expect.poll(top).toBe(120);
  await land();
  expect(await top()).toBe(120);
});

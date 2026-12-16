// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, expect, test } from "vitest";
import { createServer, type ViteDevServer } from "vite";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage, type Browser, type Page } from "../../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
let phone: Page;
beforeAll(async () => {
  server = await createServer({
    configFile: false, cacheDir: ".cache/dock-test", logLevel: "error",
    optimizeDeps: browserTestOptimizeDeps, resolve: { dedupe: ["react", "react-dom"] },
    server: { host: "127.0.0.1", port: 0, watch: null, hmr: false, fs: { allow: [resolve("."), realpathSync("node_modules/pretendard")] } },
    plugins: [{ name: "dock-test",
      configureServer(vite) {
        vite.middlewares.use((req, res, next) => {
          if (!req.url?.startsWith("/dock-test?")) return next();
          res.setHeader("Content-Type", "text/html");
          res.end('<!doctype html><html lang="ko"><title>Dock</title><div id="root"></div><script type="module" src="/dock-test.js"></script></html>');
        });
      },
      resolveId: id => id === "/dock-test.js" ? "\0dock-test" : undefined,
      // The frame in miniature: #main between the bars and a receipt in the dock. `bar` places a sticky commit bar:
      // `pane` in a workspace pane above a long list (the assignment tab's embedded bulk editor), `page` at the end of a
      // page taller than #main (a full-page wizard), `foot` at the viewport foot outside #main; `none` has no bar.
      // `flow` is a page that scrolls as a document (the phone frame): a form ending in the bar, and more below it.
      load: id => id === "\0dock-test" ? `
        import React from 'react';
        import { createRoot } from 'react-dom/client';
        import { ActionBar } from '/apps/web/src/ui/action-bar/action-bar.tsx';
        import { StatusDock } from '/apps/web/src/ui/status-dock/status-dock.tsx';
        import { WizardPattern } from '/apps/web/src/ui/patterns/wizard.tsx';
        import '/apps/web/src/app.css';
        const bar = new URLSearchParams(location.search).get('bar');
        const h = React.createElement;
        const commit = () => h(ActionBar, { sticky: true, actions: h('button', null, 'Apply') });
        const workspace = bar === 'page'
          ? h('div', { 'data-workspace': '' }, h('div', { style: { height: '1200px' } }, 'Editor'), commit())
          : h('div', { 'data-workspace': '', style: { flex: '1 1 0%', minHeight: 0, display: 'flex', flexDirection: 'column' } },
              h('div', { style: { flex: '1 1 0%', minHeight: 0, overflow: 'auto' } },
                h('div', { style: { display: 'flex', flexDirection: 'column' } }, h('div', { style: { height: '160px' } }, 'Editor'), bar === 'pane' && commit()),
                h('div', { style: { height: '900px' } }, 'Notices')));
        // A composer opened over a docked receipt (the roster's bulk appointment): its read is out until window.land().
        const reading = { isPending: true, error: null, data: undefined, refetch: () => {} };
        const read = { isPending: false, error: null, data: true, refetch: () => {} };
        function Composer() {
          const [q, setQ] = React.useState(reading);
          React.useEffect(() => { window.land = () => setQ(read); }, []);
          return h(WizardPattern, { q, frameFirst: true, head: { title: 'Bulk appointment' }, body: h('div', { style: { height: '900px' } }, 'People'),
            consequence: '3 people', actions: h('button', null, 'Apply') });
        }
        const flow = h('main', { id: 'main' },
          h('section', { style: { display: 'flex', flexDirection: 'column' } }, h('div', { style: { height: '1400px' } }, 'Form'), commit()),
          h('div', { style: { height: '900px' } }, 'Below'));
        createRoot(document.getElementById('root')).render(h(React.Fragment, null,
          bar === 'flow' ? flow : h('div', { style: { position: 'fixed', inset: 0, display: 'grid', gridTemplateRows: '72px minmax(0, 1fr) 24px' } },
            h('header'),
            h('main', { id: 'main', style: { display: 'flex', flexDirection: 'column', minHeight: 0, overflow: 'auto' } }, bar === 'composer' ? h(Composer) : workspace),
            h('footer')),
          bar === 'foot' && h('div', { style: { position: 'fixed', insetInline: 0, bottom: 0 } }, commit()),
          h(StatusDock, null, h('div', { 'data-receipt': '', style: { height: '126px', width: '400px' } }, 'Recorded'))));
      ` : undefined }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  phone = await browser.newPage({ viewport: { width: 390, height: 844 } });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

type Layout = { workspace: number; barTop: number; barBottom: number; dockTop: number; dockBottom: number };
/** The layout once the dock has stopped moving (its clearance and #main's padding answer each other a frame apart). */
async function settled(bar: string): Promise<Layout> {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}dock-test?bar=${bar}`, page.locator("[data-receipt]"));
  const read = () => page.evaluate(() => new Promise<Layout>(done => requestAnimationFrame(() => requestAnimationFrame(() => {
    const rect = (selector: string) => document.querySelector(selector)?.getBoundingClientRect();
    const dock = rect("[data-status-dock]")!;
    const commit = rect("[data-sticky]");
    done({ workspace: rect("[data-workspace]")!.height, barTop: commit?.top ?? NaN, barBottom: commit?.bottom ?? NaN, dockTop: dock.top, dockBottom: dock.bottom });
  }))));
  let last = await read();
  for (let i = 0; i < 20; i++) {
    const next = await read();
    if (JSON.stringify(next) === JSON.stringify(last)) return next;
    last = next;
  }
  throw new Error(`the dock never came to rest with bar=${bar}`);
}

test("a commit bar inside a pane or a page leaves the dock where it rests and the workspace its height", async () => {
  const rest = await settled("none");
  for (const bar of ["pane", "page"]) {
    const layout = await settled(bar);
    expect(layout.dockBottom, bar).toBe(rest.dockBottom);
    // #main's padding already keeps the bar clear of the dock: it is pinned above it, not under it.
    expect(layout.barBottom, bar).toBeLessThanOrEqual(layout.dockTop);
    if (bar === "pane") expect(layout.workspace).toBe(rest.workspace);
  }
});

test("a commit bar at the viewport foot lifts the dock above it", async () => {
  const rest = await settled("none");
  const layout = await settled("foot");
  expect(layout.dockBottom).toBeLessThan(rest.dockBottom);
  expect(layout.dockBottom).toBeLessThanOrEqual(layout.barTop);
});

// On a phone the page scrolls as a document. Scrolled on past the form, the bar leaves the viewport foot and rises
// with the page; the dock goes back to where it rests rather than following the bar up and off the top while the page
// grows under it.
test("a commit bar scrolled up off the viewport foot lets the dock come back to rest", async () => {
  await openBrowserTestPage(phone, `${server.resolvedUrls!.local[0]}dock-test?bar=flow`, phone.locator("[data-receipt]"));
  const frames = () => phone.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  // The scroll offset that puts the released bar's top 200 px below the viewport top.
  const away = await phone.evaluate(() => {
    const form = document.querySelector("section")!;
    return form.offsetTop + form.offsetHeight - document.querySelector("[data-sticky]")!.getBoundingClientRect().height - 200;
  });
  const read = () => phone.evaluate(() => ({ dock: document.querySelector("[data-status-dock]")!.getBoundingClientRect().bottom, page: document.documentElement.scrollHeight }));
  const bar = () => phone.evaluate(() => document.querySelector("[data-sticky]")!.getBoundingClientRect().bottom);
  await phone.evaluate(y => scrollTo(0, y), away);
  await frames();
  const rest = await read();
  await phone.evaluate(() => scrollTo(0, 0));
  await frames();
  expect((await read()).dock, "pinned at the foot").toBeLessThan(rest.dock);
  // A finger's scroll: many small steps. Once the bar is above the dock's foot the dock is back where it rests.
  const lifted: number[] = [];
  for (let y = 10; y <= away; y += 10) {
    await phone.evaluate(top => scrollTo(0, top), y);
    await frames();
    if (await bar() < rest.dock && (await read()).dock !== rest.dock) lifted.push(y);
  }
  expect(lifted).toEqual([]);
  await phone.evaluate(y => scrollTo(0, y), away);
  await frames();
  expect(await read()).toEqual(rest);
}, 90_000);

// The roster's bulk appointment opens with a receipt docked: the composer's commit bar is drawn with the open, so the
// dock rests above it from the first frame and does not jump when the composer's read lands.
test("a composer opened over a docked receipt draws its commit bar with the open, so the receipt never moves", async () => {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}dock-test?bar=composer`, page.locator("[data-receipt]"));
  const frames = () => page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  const dock = () => page.evaluate(() => document.querySelector("[data-status-dock]")!.getBoundingClientRect().bottom);
  await frames();
  await frames();
  const opened = await dock();
  expect(await page.locator("[data-sticky]").count(), "the commit bar while the read is out").toBe(1);
  await page.evaluate(() => (window as unknown as { land: () => void }).land());
  await page.getByText("People", { exact: true }).waitFor();
  await frames();
  await frames();
  expect(await dock()).toBe(opened);
});

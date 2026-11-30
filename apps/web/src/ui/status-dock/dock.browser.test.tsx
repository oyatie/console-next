// SPDX-License-Identifier: LicenseRef-Proprietary
import { resolve } from "node:path";
import { realpathSync } from "node:fs";
import { afterAll, beforeAll, expect, test } from "vitest";
import { createServer, type ViteDevServer } from "vite";
import { browserEngine, browserTestOptimizeDeps, openBrowserTestPage, type Browser, type Page } from "../../lib/browser-test";

let server: ViteDevServer;
let browser: Browser;
let page: Page;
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
      // `flow` is a page that scrolls as a document (the phone frame): a form ending in the bar and more below it. With
      // `late` (and always in `flow`) the receipt waits for `showReceipt(true)`.
      load: id => id === "\0dock-test" ? `
        import React from 'react';
        import { createRoot } from 'react-dom/client';
        import { ActionBar } from '/apps/web/src/ui/action-bar/action-bar.tsx';
        import { StatusDock } from '/apps/web/src/ui/status-dock/status-dock.tsx';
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
        const flow = h('main', { id: 'main' },
          h('section', { style: { display: 'flex', flexDirection: 'column' } }, h('div', { style: { height: '1400px' } }, 'Form'), commit()),
          h('div', { style: { height: '900px' } }, 'Below'));
        function App() {
          const [receipt, show] = React.useState(bar !== 'flow' && !new URLSearchParams(location.search).has('late'));
          window.showReceipt = show;
          return h(React.Fragment, null,
            bar === 'flow' ? flow : h('div', { style: { position: 'fixed', inset: 0, display: 'grid', gridTemplateRows: '72px minmax(0, 1fr) 24px' } },
              h('header'),
              h('main', { id: 'main', style: { display: 'flex', flexDirection: 'column', minHeight: 0, overflow: 'auto' } }, workspace),
              h('footer')),
            bar === 'foot' && h('div', { style: { position: 'fixed', insetInline: 0, bottom: 0 } }, commit()),
            receipt && h(StatusDock, null, h('div', { 'data-receipt': '', style: { height: '126px', width: '400px' } }, 'Recorded')));
        }
        createRoot(document.getElementById('root')).render(h(App));
      ` : undefined }],
  });
  await server.listen();
  browser = await browserEngine().launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
}, 60_000);
afterAll(async () => { await browser?.close(); await server?.close(); });

type Layout = { workspace: number; barTop: number; barBottom: number; dockTop: number; dockBottom: number };
/** The layout once the dock has stopped moving (its clearance and #main's padding answer each other a frame apart). */
async function settled(bar: string, late = false): Promise<Layout> {
  await openBrowserTestPage(page, `${server.resolvedUrls!.local[0]}dock-test?bar=${bar}${late ? "&late" : ""}`, page.locator(late ? "#main" : "[data-receipt]"));
  if (late) await page.evaluate(() => (window as unknown as { showReceipt: (v: boolean) => void }).showReceipt(true));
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
  // Also with the receipt arriving after the bar: #main's padding takes the receipt in before the bar is measured.
  for (const [bar, late] of [["pane", false], ["page", false], ["page", true]] as const) {
    const layout = await settled(bar, late);
    expect(layout.dockBottom, bar).toBe(rest.dockBottom);
    // #main's padding already keeps the bar clear of the dock: it is pinned above it, not under it.
    expect(layout.barBottom, bar).toBeLessThanOrEqual(layout.dockTop);
    if (bar === "pane") expect(layout.workspace).toBe(rest.workspace);
  }
});

// On a phone the page scrolls as a document and the dock spans the width: a bar scrolled over the dock's resting place
// is lifted clear of, whether the receipt arrives there or the page jumps past and comes back.
test("a receipt never covers a commit bar the page scrolls over the dock's resting place", async () => {
  const phone = await browser.newPage({ viewport: { width: 390, height: 844 } });
  await openBrowserTestPage(phone, `${server.resolvedUrls!.local[0]}dock-test?bar=flow`, phone.locator("[data-sticky]"));
  const frames = () => phone.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
  // Scrolls so the bar, released from the viewport foot, has its top at `y`.
  const place = async (y: number) => { await phone.evaluate(top => {
    const form = document.querySelector("section")!;
    scrollTo(0, form.offsetTop + form.offsetHeight - document.querySelector("[data-sticky]")!.getBoundingClientRect().height - top);
  }, y); await frames(); };
  const show = async (on: boolean) => { await phone.evaluate(v => (window as unknown as { showReceipt: (v: boolean) => void }).showReceipt(v), on); await frames(); };
  const dock = () => phone.evaluate(() => document.querySelector("[data-status-dock]")!.getBoundingClientRect().toJSON() as DOMRect);
  // Asked again after a resize, so a verdict that flips on its own last answer is caught.
  const covered = async () => {
    const hit = () => phone.evaluate(() => {
      const b = document.querySelector("[data-sticky] button")!.getBoundingClientRect();
      return Boolean(document.elementFromPoint(b.left + b.width / 2, b.top + b.height / 2)?.closest("[data-receipt]"));
    });
    const first = await hit();
    await phone.evaluate(() => dispatchEvent(new Event("resize")));
    await frames();
    return [first, await hit()];
  };
  await place(200);
  await show(true);
  const rest = await dock();
  const over = (rest.top + rest.bottom) / 2 - 10;
  await show(false);
  await place(over);
  await show(true);
  expect(await covered(), "a receipt arriving").toEqual([false, false]);
  // Pinned at the viewport foot, then released far above the dock in one jump.
  await phone.evaluate(() => scrollTo(0, 0));
  await frames();
  expect(await covered(), "pinned").toEqual([false, false]);
  await place(200);
  expect((await dock()).bottom, "back at rest").toBe(rest.bottom);
  await place(over);
  expect(await covered(), "scrolled back").toEqual([false, false]);
  await phone.close();
});

test("a commit bar at the viewport foot lifts the dock above it", async () => {
  const rest = await settled("none");
  const layout = await settled("foot");
  expect(layout.dockBottom).toBeLessThan(rest.dockBottom);
  expect(layout.dockBottom).toBeLessThanOrEqual(layout.barTop);
});

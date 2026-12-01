// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  // The layer draws a mark at the top of the area it is given (`visible`), the area clear of the floating bars. The
  // keyboard's box (`keep`) sits where the top bar lands over it; `low()` moves it near the bottom, where a receipt
  // taller than the find's status lands over it when the top bar goes.
  mounted = await mountBrowserModule({
    slug: "org-canvas-bars",
    readySelector: "#edge",
    viewport: { width: 1280, height: 720 },
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { OrgCanvas } from '/apps/web/src/ui/org-canvas/org-canvas.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      function Screen() {
        const [top, setTop] = useState(false);
        const [low, setLow] = useState(false);
        window.low = () => setLow(true);
        return h('div', null,
          h('button', { id: 'toggle', onKeyDown: e => { if (e.key === 'Enter') setTop(v => !v); } }, 'crumbs'),
          h('div', { style: { display: 'flex', height: '600px' } },
            h(OrgCanvas, {
              label: 'chart', resetKey: 'r', size: { w: 600, h: 1200 }, lines: [], minimap: false, keep: { x: 10, y: low ? 480 : 10, w: 50, h: 20 },
              top: top ? h('p', { id: 'bar', style: { height: '60px', margin: 0 } }, 'crumbs') : undefined,
              gutter: low && !top ? h('p', { id: 'receipt', style: { height: '120px', margin: 0 } }, 'receipt') : undefined,
              layer: (zoom, visible) => h('i', { id: 'edge', style: { position: 'absolute', left: 0, top: visible.y + 'px', width: '8px', height: '8px' } }),
            }, h('b', { id: 'box', style: { position: 'absolute', left: '10px', top: '10px', width: '50px', height: '20px' } }),
              h('b', { id: 'low', style: { position: 'absolute', left: '10px', top: '480px', width: '50px', height: '20px' } }))));
      }
      createRoot(document.getElementById('root')).render(h(Screen));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

/**
 * Every frame from now on: where the clear area starts, where it should (8 px under the top bar, or the canvas's top),
 * and where the chart's box is.
 */
const sample = (page: MountedGallery["page"]) => page.evaluate(() => {
  const frames: { edge: number; want: number; box: number }[] = [];
  (window as unknown as { edges: typeof frames }).edges = frames;
  const tick = () => {
    const edge = document.getElementById("edge")!;
    const bar = document.getElementById("bar")?.parentElement;
    const viewport = edge.closest("section")!.firstElementChild!;
    frames.push({ edge: edge.getBoundingClientRect().top, want: bar ? bar.getBoundingClientRect().bottom + 8 : viewport.getBoundingClientRect().top, box: document.getElementById("box")!.getBoundingClientRect().top });
    requestAnimationFrame(tick);
  };
  requestAnimationFrame(tick);
});
const frames = (page: MountedGallery["page"]) => page.evaluate(() => (window as unknown as { edges: { edge: number; want: number; box: number }[] }).edges.splice(0));

// The find's crumbs come and go with its text: a toolbar placed in the clear area must not wait a frame (and a read
// landing meanwhile) to learn where the area starts, or it is drawn once and then moves while the user aims at it.
// The chart itself stays where the user sees it, untouched view or not: the bar answers what they typed.
test("a top bar that comes or goes is allowed for in the frame that draws it, and the chart stays put", async () => {
  const { page } = mounted;
  await sample(page);
  const box = (await page.locator("#box").boundingBox())!.y;
  await page.locator("#toggle").focus();
  for (const shown of [true, false]) {
    await page.keyboard.press("Enter");
    await expect.poll(() => page.locator("#bar").count()).toBe(shown ? 1 : 0);
    await page.waitForTimeout(300);
    const seen = await frames(page);
    expect(seen.length).toBeGreaterThan(5);
    for (const f of seen) {
      expect(Math.round(f.edge), `${shown ? "with" : "without"} the bar: ${JSON.stringify(seen)}`).toBe(Math.round(f.want));
      expect(f.box, `the chart under the bar: ${JSON.stringify(seen)}`).toBe(box);
    }
  }
});

// Find closing can swap its status for a taller receipt in the same commit: the keyboard's box is still brought clear
// of the bottom bar in that commit, never a frame later.
test("the keyboard's box is kept clear of a bottom bar that grows as the top bar goes", async () => {
  const { page } = mounted;
  await page.locator("#toggle").focus();
  await page.keyboard.press("Enter");
  await expect.poll(() => page.locator("#bar").count()).toBe(1);
  await page.evaluate(() => (window as unknown as { low: () => void }).low());
  await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
  const clear = () => page.evaluate(() => {
    const low = document.getElementById("low")!.getBoundingClientRect();
    const bar = document.querySelector("section")!.lastElementChild!.getBoundingClientRect();
    return { low: low.bottom, bar: bar.top, receipt: !!document.getElementById("receipt") };
  });
  const before = await clear();
  expect(before.low, "clear of the bottom bar before").toBeLessThanOrEqual(before.bar - 8);
  await page.evaluate(() => {
    const seen: { low: number; bar: number; receipt: boolean }[] = [];
    (window as unknown as { lows: typeof seen }).lows = seen;
    const tick = () => {
      const low = document.getElementById("low")!.getBoundingClientRect();
      const bar = document.querySelector("section")!.lastElementChild!.getBoundingClientRect();
      seen.push({ low: low.bottom, bar: bar.top, receipt: !!document.getElementById("receipt") });
      requestAnimationFrame(tick);
    };
    requestAnimationFrame(tick);
  });
  await page.keyboard.press("Enter");
  await expect.poll(() => page.locator("#receipt").count()).toBe(1);
  await page.waitForTimeout(300);
  const seen = await page.evaluate(() => (window as unknown as { lows: { low: number; bar: number; receipt: boolean }[] }).lows.splice(0));
  expect(seen.filter(f => f.receipt).length).toBeGreaterThan(5);
  for (const f of seen) expect(Math.round(f.low), `the box under a grown bottom bar: ${JSON.stringify(seen)}`).toBeLessThanOrEqual(Math.round(f.bar - 8));
});

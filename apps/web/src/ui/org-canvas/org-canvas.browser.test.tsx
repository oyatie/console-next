// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  // The layer draws a mark at the top of the area it is given (`visible`), the area clear of the floating bars. The
  // keyboard's box (`keep`) sits where the top bar lands over it.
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
        return h('div', null,
          h('button', { id: 'toggle', onKeyDown: e => { if (e.key === 'Enter') setTop(v => !v); } }, 'crumbs'),
          h('div', { style: { display: 'flex', height: '600px' } },
            h(OrgCanvas, {
              label: 'chart', resetKey: 'r', size: { w: 600, h: 1200 }, lines: [], minimap: false, keep: { x: 10, y: 10, w: 50, h: 20 },
              top: top ? h('p', { id: 'bar', style: { height: '60px', margin: 0 } }, 'crumbs') : undefined,
              layer: (zoom, visible) => h('i', { id: 'edge', style: { position: 'absolute', left: 0, top: visible.y + 'px', width: '8px', height: '8px' } }),
            }, h('b', { id: 'box', style: { position: 'absolute', left: '10px', top: '10px', width: '50px', height: '20px' } }))));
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

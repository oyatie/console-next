// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../../lib/gallery-browser-test";

let mounted: MountedGallery;
type Area = { x: number; y: number; w: number; h: number };
/**
 * The area clear of the canvas's bars; `fresh` mounts the toolbar anew (another box hovered), `boxY` moves the box,
 * `view` is the canvas's pan and zoom once the user has moved the chart.
 */
type Shown = Area & { fresh?: boolean; boxY?: number; view?: { x?: number; y?: number; zoom?: number } };

beforeAll(async () => {
  // One workplace box at (400, 100) on a 1000 × 600 stage (or lower, by `boxY`), its toolbar placed inside the `visible` area the test sets.
  mounted = await mountBrowserModule({
    slug: "node-tools-kept",
    readySelector: "#stage",
    viewport: { width: 1280, height: 720 },
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { createMemoryHistory, createRootRoute, createRoute, createRouter, RouterProvider } from '@tanstack/react-router';
      import { loadCatalog } from '@console/i18n';
      import { NodeTools } from '/apps/web/src/features/structure/ui/node-tools.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      const node = { id: 'a', kind: 'site', name: 'HQ', headcount: 0, chips: [], unitId: 'u', entityId: 'e', depth: 2, children: [] };
      function Stage() {
        const [shown, setShown] = useState(null);
        window.show = (visible) => setShown(s => ({ n: s && visible.fresh ? s.n + 1 : (s?.n ?? 0), visible }));
        const box = { node, lod: 'm', x: 400, y: shown?.visible.boxY ?? 100, w: 224, h: 56 };
        const layout = { boxes: [box], lines: [], w: 1000, h: 600, lod: 'near' };
        return h('div', { id: 'stage', style: { position: 'absolute', left: 0, top: 0, width: '1000px', height: '600px' } },
          shown && h(NodeTools, { key: shown.n, box, layout, scale: 1, view: { zoom: 1, x: 0, y: 0, ...shown.visible.view }, visible: shown.visible, g: { add() {} }, canEdit: true }));
      }
      const root = createRootRoute();
      const app = createRoute({ getParentRoute: () => root, id: 'app' });
      const org = createRoute({ getParentRoute: () => app, path: 'org', component: Stage });
      const router = createRouter({ routeTree: root.addChildren([app.addChildren([org])]), history: createMemoryHistory({ initialEntries: ['/org'] }) });
      createRoot(document.getElementById('root')).render(h(RouterProvider, { router }));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

const whole = { x: 0, y: 0, w: 1000, h: 600 };
/** Sets what the toolbar is shown with, then its box once two frames have drawn it. */
async function show(visible: Shown) {
  const { page } = mounted;
  await page.evaluate(v => (window as unknown as { show: (v: Shown) => void }).show(v), visible);
  await page.evaluate(() => new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r))));
  const tools = page.getByRole("toolbar", { name: /^HQ\b/ });
  await expect.poll(() => tools.getAttribute("data-ready")).toBe("true");
  return { box: await tools.boundingBox(), buttons: await tools.locator("button, a").count() };
}

// A bar or a panel leaving (the find's crumbs closing) gives the toolbar room it did not have: it stays where the
// user saw it. Only an area that now covers it, a box landing on it, or the box moving or zooming places it again.
test("a placed toolbar stays put when the clear area grows, and moves when its box moves or it is covered", async () => {
  const placed = await show({ x: 0, y: 80, w: 1000, h: 520, fresh: true });
  expect(placed.box!.y, "drawn below the box: there is no room above it").toBe(170);
  expect(await show(whole)).toEqual(placed);
  // The area now ends at 180, across the toolbar drawn at 170: placed again, above the box.
  const covered = await show({ x: 0, y: 0, w: 1000, h: 180 });
  expect(covered.box!.y + covered.box!.height).toBeLessThanOrEqual(180);
  expect(covered.box!.y).toBeLessThan(100);
  const moved = await show({ ...whole, boxY: 300 });
  expect(moved.box!.y, "the box moved: placed again, above it").toBe(300 - moved.box!.height - 4);
});

test("a toolbar drawn in its compact form keeps that form and place when room opens around it", async () => {
  const tight = await show({ x: 380, y: 90, w: 264, h: 76, fresh: true });
  expect(tight.buttons, "only the add action fits").toBe(1);
  expect(await show(whole)).toEqual(tight);
});

// The user moving the chart is the one time a kept toolbar may move: panned or zoomed into room, it takes its full
// form above its box again, so the detail and register actions come back.
for (const [moved, view] of [["pans down", { y: 40 }], ["pans sideways", { x: -40 }], ["zooms", { zoom: 1.1 }]] as const) test(`a toolbar kept in its compact form is placed again once the user ${moved}`, async () => {
  const tight = await show({ x: 380, y: 90, w: 264, h: 76, fresh: true });
  expect(tight.buttons, "only the add action fits").toBe(1);
  expect(await show(whole)).toEqual(tight);
  const placed = await show({ ...whole, view });
  expect(placed.buttons, "the full form: add, detail and register").toBe(3);
  expect(placed.box!.y + placed.box!.height, "above its box").toBeLessThanOrEqual(100);
});

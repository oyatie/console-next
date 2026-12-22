// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  // A selected department box as the chart draws it: name, headcount, and its menu in the top corner.
  mounted = await mountBrowserModule({
    slug: "org-node-corner",
    readySelector: "#count",
    viewport: { width: 800, height: 400 },
    moduleCode: `
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { OrgNode, NodeRow, NodeLine } from '/apps/web/src/ui/org-canvas/org-node.tsx';
      import { NodeActions } from '/apps/web/src/ui/org-canvas/node-actions.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      createRoot(document.getElementById('root')).render(
        h('div', { style: { position: 'relative', width: '600px', height: '300px' } },
          h(OrgNode, { level: 'dept', box: { x: 20, y: 20, w: 190, h: 64 }, states: ['sel'] },
            h(NodeRow, { name: 'Planning and management team', count: h('span', { id: 'count' }, '1,234 people') }),
            h(NodeLine, null, 'No head'),
            h(NodeActions, null, h('button', { id: 'menu', className: 'btn', type: 'button' }, '...'))),
          h(OrgNode, { level: 'site', box: { x: 240, y: 20, w: 190, h: 64 } },
            h(NodeRow, { name: 'Journey Incheon Distribution and Logistics Depot', count: '0' }))));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

// The selected box's menu sat over its headcount: the count read as a stray bracket beside the menu.
test("a selected box's corner menu never covers its headcount", async () => {
  const { page } = mounted;
  const count = (await page.locator("#count").boundingBox())!;
  const menu = (await page.locator("#menu").boundingBox())!;
  const overlap = Math.min(count.x + count.width, menu.x + menu.width) - Math.max(count.x, menu.x) > 0
    && Math.min(count.y + count.height, menu.y + menu.height) - Math.max(count.y, menu.y) > 0;
  expect(overlap, JSON.stringify({ count, menu })).toBe(false);
  // Still read whole, not cut to a fragment.
  expect(await page.locator("#count").evaluate((el) => el.scrollWidth <= el.clientWidth + 1)).toBe(true);
});

// A box is a fixed size, so a long name ends in an ellipsis; the whole name stays one hover away.
test("a box whose name is cut keeps the whole name in its tooltip", async () => {
  const name = mounted.page.getByText("Journey Incheon Distribution and Logistics Depot", { exact: true });
  expect(await name.evaluate((el) => el.scrollWidth > el.clientWidth)).toBe(true);
  expect(await name.getAttribute("title")).toBe("Journey Incheon Distribution and Logistics Depot");
});

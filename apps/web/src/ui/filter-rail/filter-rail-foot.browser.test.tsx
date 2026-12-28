// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as element } from "@playwright/test";
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

// A list page from 768 to 1023 px, where the page scrolls as a whole; its filters and its list come in with land().
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "filter-rail-foot-test",
    readySelector: "[data-pattern='list-record']",
    viewport: { width: 1000, height: 600 },
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { FilterRail } from '/apps/web/src/ui/filter-rail/filter-rail.tsx';
      import { ListRecord } from '/apps/web/src/ui/patterns/list-record.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      const read = { isPending: false, isSuccess: true, status: 'success', error: null, data: {}, refetch() {} };
      const boxes = label => Array.from({ length: 30 }, (_, n) => ({ id: label + n, label: label + ' ' + n, checked: false, onChange() {} }));
      const items = boxes('filter');
      const nodes = boxes('place').map(place => ({ ...place, expandLabel: 'open ' + place.label, onToggleExpand() {}, children: boxes('under it') }));
      function Page() {
        const [landed, setLanded] = useState(false);
        window.land = () => setLanded(true);
        const rail = h(FilterRail, { label: 'filters', toggleLabel: 'filters', groups: landed ? [{ id: 'all', title: 'all', items }] : [], org: landed ? { title: 'places', nodes, last: true } : undefined, reset: { label: 'clear', onReset() {} } });
        return h('div', { style: { height: '500px', overflow: 'auto' } }, h(ListRecord, { q: read, head: { title: 'list' }, rail, list: landed ? h('div', { style: { height: '2000px' } }, 'rows') : null }));
      }
      createRoot(document.getElementById('root')).render(h(Page));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test("below the desktop width the button under the filters stays in view and in place while they and the list come in", async () => {
  const { page } = mounted, clear = page.getByRole("button", { name: "clear", exact: true });
  const before = (await clear.boundingBox())!;
  expect(before.y + before.height).toBeLessThanOrEqual(500);
  await page.evaluate(() => (window as unknown as { land: () => void }).land());
  await element(page.getByText("rows", { exact: true })).toBeVisible();
  expect(await clear.boundingBox()).toEqual(before);
  // Nothing a keyboard goes through comes to rest under it, the arrows of the places included.
  const each = Array.from({ length: 30 }, (_, n) => n), box = (name: string) => page.getByRole("checkbox", { name, exact: true });
  await box("filter 0").focus();
  const places = each.flatMap(n => [page.getByRole("button", { name: `open place ${n}`, exact: true }), box(`place ${n}`)]);
  for (const stop of [...each.slice(1).map(n => box(`filter ${n}`)), ...places]) {
    await page.keyboard.press("Tab");
    await element(stop).toBeFocused();
    const at = (await stop.boundingBox())!;
    expect(at.y + at.height, String(stop)).toBeLessThanOrEqual((await clear.boundingBox())!.y);
  }
});

// SPDX-License-Identifier: LicenseRef-Proprietary
import { expect as element } from "@playwright/test";
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

// A list page from 768 to 1023 px, where the page scrolls as a whole; its filters and its list come in with land().
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "filter-rail-test",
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
      const items = Array.from({ length: 30 }, (_, n) => ({ id: String(n), label: 'filter ' + n, checked: false, onChange() {} }));
      const place = { id: 'p', label: 'place', checked: false, onChange() {}, expandLabel: 'open place', onToggleExpand() {}, children: [{ id: 'c', label: 'under it', checked: false, onChange() {} }] };
      function Page() {
        const [landed, setLanded] = useState(false);
        window.land = () => setLanded(true);
        const rail = h(FilterRail, { label: 'filters', toggleLabel: 'filters', groups: landed ? [{ id: 'all', title: 'all', items }] : [], org: landed ? { title: 'places', nodes: [place], last: true } : undefined, reset: { label: 'clear', onReset() {} } });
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
  // Nothing a keyboard goes through comes to rest under it, the arrow of a place included.
  await page.getByRole("checkbox", { name: "filter 0", exact: true }).focus();
  const boxes = Array.from({ length: 29 }, (_, n) => page.getByRole("checkbox", { name: `filter ${n + 1}`, exact: true }));
  for (const stop of [...boxes, page.getByRole("button", { name: "open place", exact: true })]) {
    await page.keyboard.press("Tab");
    await element(stop).toBeFocused();
    const box = (await stop.boundingBox())!;
    expect(box.y + box.height, String(stop)).toBeLessThanOrEqual((await clear.boundingBox())!.y);
  }
});

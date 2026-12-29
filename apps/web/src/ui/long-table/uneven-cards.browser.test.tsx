// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "long-table-uneven-cards-test",
    readySelector: "[role=grid]",
    lang: "en",
    viewport: { width: 390, height: 900 },
    moduleCode: `
      import React from 'react';
      import { createRoot } from 'react-dom/client';
      import { i18n, loadCatalog } from '@console/i18n';
      import { LongTable } from '/apps/web/src/ui/long-table/long-table.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('en');
      i18n.set('en');
      const h = React.createElement;
      const columns = [{ id: 'name', header: 'Name', rowHeader: true, card: 'title', cell: r => h('span', { 'data-tall': '', style: { display: 'block', height: r.height } }, r.id) }];
      const root = createRoot(document.getElementById('root'));
      window.show = heights => {
        const rows = heights.map((height, n) => ({ id: 'Row ' + n, height }));
        root.render(h('main', { key: rows.length, style: { display: 'flex', flexDirection: 'column', height: 671 } },
          h(LongTable, { label: 'Uneven', rows, columns, rowId: r => r.id, total: rows.length, hasMore: false, onLoadMore() {}, empty: 'None', onRowAction: id => { document.body.dataset.opened = id; } })));
      };
      window.show([65, 65, 65, 87, 65, 87, 65, 65, 65]);
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

// The estimate of an unseen card once followed whichever card was drawn first: with cards of two heights each new
// estimate moved another card to the top, and the page never answered again.
test("a phone list whose cards differ in height opens a card from its end", async () => {
  const { page } = mounted;
  const grid = page.getByRole("grid", { name: "Uneven", exact: true });
  await grid.evaluate(el => { el.scrollTop = el.scrollHeight; });
  // React Aria draws a scrolling list differently until it has rested for 300 ms.
  await page.waitForTimeout(500);
  await page.getByText("Row 6", { exact: true }).click({ timeout: 5_000 });
  await expect.poll(() => page.evaluate(() => document.body.dataset.opened)).toBe("Row 6");
}, 30_000);

// A card's element is used again for another row: a guess that followed the element kept two unseen cards trading places.
test("a phone list whose cards differ in height comes to rest", async () => {
  const { page } = mounted;
  await page.setViewportSize({ width: 390, height: 636 });
  await page.evaluate(() => (window as unknown as { show(heights: number[]): void }).show([65, 87, 87, 87, 87, 65, 87, 65, 87, 65, 87, 87, 65, 87, 87, 87, 87, 87]));
  await page.getByText("Row 2", { exact: true }).waitFor();
  const grid = page.getByRole("grid", { name: "Uneven", exact: true });
  for (const [part, more] of [[1, 0], [0.6, 5], [0.15, 5]] as const) {
    await grid.evaluate((el, [part, more]) => { el.scrollTop = (el.scrollHeight - el.clientHeight) * part + more; }, [part, more] as const);
    await page.waitForTimeout(700);
  }
  expect(await grid.evaluate(el => new Promise<number>(resolve => {
    let changes = 0;
    new MutationObserver(list => { changes += list.length; }).observe(el, { subtree: true, childList: true, attributes: true, characterData: true });
    setTimeout(() => resolve(changes), 300);
  }))).toBe(0);
}, 30_000);

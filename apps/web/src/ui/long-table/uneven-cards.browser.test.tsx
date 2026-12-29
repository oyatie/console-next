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
      const rows = Array.from({ length: 9 }, (_, n) => ({ id: 'Row ' + n, height: [3, 5].includes(n) ? 87 : 65 }));
      const columns = [{ id: 'name', header: 'Name', rowHeader: true, card: 'title', cell: r => h('span', { 'data-tall': '', style: { display: 'block', height: r.height } }, r.id) }];
      createRoot(document.getElementById('root')).render(h('main', { style: { display: 'flex', flexDirection: 'column', height: 671 } },
        h(LongTable, { label: 'Uneven', rows, columns, rowId: r => r.id, total: rows.length, hasMore: false, onLoadMore() {}, empty: 'None', onRowAction: id => { document.body.dataset.opened = id; } })));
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

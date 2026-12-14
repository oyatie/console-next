// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

// A phone list drawn inside a page the shell still holds: unseen (visibility: hidden) until its phase reads answer or
// their deadline passes, as the shell's phase band holds every page.
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "long-table-held-page-test",
    readySelector: "#held",
    lang: "en",
    viewport: { width: 390, height: 844 },
    moduleCode: `
      import React, { useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { i18n, loadCatalog } from '@console/i18n';
      import { LongTable } from '/apps/web/src/ui/long-table/long-table.tsx';
      import { PagePhase } from '/apps/web/src/ui/page/page-scope.ts';
      import band from '/apps/web/src/shell/phase-band.module.css';
      import '/apps/web/src/app.css';
      await loadCatalog('en');
      i18n.set('en');
      const h = React.createElement;
      const rows = ['North', 'South', 'East'].map(id => ({ id }));
      const columns = [
        { id: 'name', header: 'Name', rowHeader: true, card: 'title', cell: r => h('span', { 'data-tall': '', style: { display: 'block', height: '72px' } }, r.id) },
        { id: 'act', header: 'Act', card: 'action', focusMode: 'child', cell: r => h('button', { type: 'button', onClick: () => { document.body.dataset.picked = r.id; } }, 'Rename ' + r.id) },
      ];
      // Made once, as the shell's band receives its page: revealing the page re-renders the band, not the table.
      const table = h('main', null, h(LongTable, { label: 'Units', rows, columns, rowId: r => r.id, total: rows.length, hasMore: false, onLoadMore() {}, empty: 'None', density: 'compact', mobileLayout: 'compact' }));
      function App() {
        const [settled, settle] = useState(false);
        window.reveal = () => settle(true);
        return h(PagePhase, { value: { slot: null, settled } }, h('p', { id: 'held' }, settled ? 'Shown' : 'Held'),
          h('div', { className: band.content, 'data-phase-pending': settled ? undefined : '', inert: !settled, 'aria-hidden': settled ? undefined : true },
            table));
      }
      createRoot(document.getElementById('root')).render(h(App));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

// A row measured while unseen keeps its estimate; once shown, the first press re-measured the rows and the card under
// the pointer moved before the release, so the press landed on nothing.
test("a phone list drawn while its page is held measures its cards once shown, before any press", async () => {
  const { page } = mounted;
  await page.waitForFunction(() => document.querySelectorAll("[role=grid] [data-tall]").length === 3);
  await page.evaluate(() => new Promise(requestAnimationFrame));
  await page.evaluate(() => (window as unknown as { reveal: () => void }).reveal());
  await page.waitForFunction(() => !document.querySelector("[data-phase-pending]"));
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  const rows = await page.locator('[role="grid"] [role="row"]:has([data-tall])').evaluateAll(els => els.map(el => {
    const box = el.getBoundingClientRect();
    return { top: box.top, bottom: box.bottom, height: box.height, card: el.querySelector<HTMLElement>("[data-tall]")!.closest<HTMLElement>("[role=rowheader]")!.scrollHeight };
  }));
  expect(rows).toHaveLength(3);
  for (const [i, row] of rows.entries()) {
    expect(row.height).toBeGreaterThanOrEqual(row.card);
    if (i > 0) expect(row.top).toBeGreaterThanOrEqual(rows[i - 1]!.bottom - 1);
  }
  const rename = page.getByRole("button", { name: "Rename East", exact: true });
  const before = await rename.boundingBox();
  await rename.click();
  expect(await page.evaluate(() => document.body.dataset.picked)).toBe("East");
  expect(await rename.boundingBox()).toEqual(before);
}, 30_000);

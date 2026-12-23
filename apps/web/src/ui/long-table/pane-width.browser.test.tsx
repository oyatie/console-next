// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

// A list beside a pane, as a roster beside its record: the open pane takes width and two of the columns.
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "long-table-pane-width-test",
    readySelector: "[role=grid]",
    lang: "en",
    viewport: { width: 1440, height: 800 },
    moduleCode: `
      import React, { useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { flushSync } from 'react-dom';
      import { i18n, loadCatalog } from '@console/i18n';
      import { LongTable } from '/apps/web/src/ui/long-table/long-table.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('en');
      i18n.set('en');
      const h = React.createElement;
      const rows = ['North', 'South', 'East'].map(id => ({ id }));
      const column = (id, width) => ({ id, header: id, rowHeader: id === 'name', width, cell: r => r.id });
      const columns = [column('name', 104), column('entity', 120), column('place', '1fr'), column('grade', 52), column('hired', 84)];
      function App() {
        const [open, setOpen] = useState(false);
        window.setPane = value => flushSync(() => setOpen(value));
        return h('div', { style: { display: 'flex' } },
          h('div', { style: { flex: '1 1 0%', minWidth: 0 } }, h(LongTable, { label: 'People', rows, columns: open ? columns.filter(c => c.id !== 'entity' && c.id !== 'grade') : columns, rowId: r => r.id, hasMore: false, onLoadMore() {}, empty: 'None', density: 'compact' })),
          open ? h('aside', { style: { flex: '0 0 440px' } }, 'Record') : null);
      }
      createRoot(document.getElementById('root')).render(h(App));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

test.each([1440, 1280])("the columns take their new places in the frame a pane beside the table opens or closes at %s px", async width => {
  const { page } = mounted;
  await page.setViewportSize({ width, height: 800 });
  const frames = await page.evaluate(async () => {
    const grid = document.querySelector<HTMLElement>("[role=grid]")!;
    const settled = () => new Promise(resolve => setTimeout(resolve, 200));
    const lefts = () => [...grid.querySelectorAll("[role=columnheader]")].map(head => Math.round(head.getBoundingClientRect().left));
    await settled();
    const result = [];
    for (const open of [true, false]) {
      (window as unknown as { setPane: (open: boolean) => void }).setPane(open);
      // Observing after the table does, this one is told its size last, just before the browser paints the frame.
      const painted = await new Promise<number[]>(resolve => {
        const observer = new ResizeObserver(() => { observer.disconnect(); resolve(lefts()); });
        observer.observe(grid);
      });
      await settled();
      result.push({ painted, settled: lefts() });
    }
    return result;
  });
  expect(frames.map(frame => frame.settled.length)).toEqual([3, 5]);
  for (const frame of frames) expect(frame.painted).toEqual(frame.settled);
});

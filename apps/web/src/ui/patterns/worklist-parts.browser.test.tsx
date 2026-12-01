// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "worklist-parts-test",
    readySelector: "select",
    viewport: { width: 390, height: 844 },
    moduleCode: `
      import React from 'react';
      import { createRoot } from 'react-dom/client';
      import { WorklistSegmentBar } from '/apps/web/src/ui/patterns/worklist-parts.tsx';
      import '/apps/web/src/app.css';
      const items = [{ id: 'all', label: 'All', count: 3 }, { id: 'open', label: 'Open', count: '' }, { id: 'closed', label: 'Closed' }];
      createRoot(document.getElementById('root')).render(
        React.createElement(WorklistSegmentBar, { label: 'Status', phoneSelect: true, items, value: 'all', onChange: () => {} }));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

// A count still loading holds its slot on the chips (an empty string); the phone's select names no count for it.
test("the phone status select names only the counts it has", async () => {
  expect(await mounted.page.locator("option").allTextContents()).toEqual(["All (3)", "Open", "Closed"]);
});

// The exit list's head on a phone: its status select, the search, then the list. The counts answer after the page is
// drawn and the select's options take them: nothing in the head may move or resize for that.
test("a phone status select whose counts answer late keeps its size and moves neither the search nor the list", async () => {
  const head = await mountBrowserModule({
    slug: "worklist-parts-late-counts-test",
    readySelector: "input[type=search]",
    viewport: { width: 390, height: 844 },
    moduleCode: `
      import React from 'react';
      import { createRoot } from 'react-dom/client';
      import { flushSync } from 'react-dom';
      import { loadCatalog, t } from '@console/i18n';
      import { EXIT_CASE_STATUS, label } from '/apps/web/src/lib/labels.ts';
      import { ListRecord } from '/apps/web/src/ui/patterns/list-record.tsx';
      import { WorklistSearchField, WorklistSegmentBar } from '/apps/web/src/ui/patterns/worklist-parts.tsx';
      import '/apps/web/src/app.css';
      document.documentElement.dataset.experience = 'console';
      await loadCatalog('ko');
      const names = [t('exit.list.chip.open'), ...['REPORTED', 'HR_CONFIRMED', 'HQ_CONFIRMED', 'SETTLEMENT_READY', 'APPROVAL_DRAFTED'].map(s => label(EXIT_CASE_STATUS, s)), t('exit.list.chip.closed'), t('exit.list.chip.all')];
      let counts = names.map(() => '');
      const q = { isPending: false, error: null, data: { ready: true }, refetch: () => {} };
      const root = createRoot(document.getElementById('root'));
      const render = () => root.render(React.createElement(ListRecord, {
        q, head: { title: t('exit.list.title') },
        views: React.createElement(WorklistSegmentBar, { label: t('exit.list.chips'), phoneSelect: true, size: 'sm', value: names[0], onChange: () => {}, items: names.map((name, i) => ({ id: name, label: name, count: counts[i] })) }),
        find: React.createElement(WorklistSearchField, { label: t('exit.list.find'), value: '', onChange: () => {} }),
        list: React.createElement('div', { id: 'list' }),
      }));
      flushSync(render);
      window.landCounts = () => flushSync(() => { counts = [12, 3, 2, 4, 1, 2, 135, 147]; render(); });
    `,
  });
  try {
    const boxes = () => head.page.evaluate(() => ["select", "input[type=search]", "#list"].map(selector => {
      const { x, y, width } = document.querySelector(selector)!.getBoundingClientRect();
      return [Math.round(x), Math.round(y), Math.round(width)];
    }));
    const before = await boxes();
    await head.page.evaluate(() => (window as unknown as { landCounts: () => void }).landCounts());
    expect(await head.page.locator("option").first().textContent()).toMatch(/\(12\)$/);
    expect(await boxes()).toEqual(before);
  } finally {
    await head.close();
  }
}, 60_000);

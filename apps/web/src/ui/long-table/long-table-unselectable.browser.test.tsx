// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, expect, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;

beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "long-table-unselectable",
    readySelector: '[data-row-id="C"]',
    viewport: { width: 1440, height: 900 },
    // B cannot be picked (a job is already acting on it) but still opens; A and C pick as usual.
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { LongTable } from '/apps/web/src/ui/long-table/long-table.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      document.documentElement.dataset.experience = 'console';
      const rows = ['A', 'B', 'C'].map(id => ({ id }));
      const columns = [{ id: 'name', header: 'Name', rowHeader: true, cell: r => r.id, width: 200 }];
      window.opened = [];
      function Harness() {
        const [selection, setSelection] = useState({ kind: 'ids', ids: new Set() });
        window.picked = [...selection.ids].sort();
        return h(LongTable, { label: 'Rows', rows, columns, rowId: r => r.id, hasMore: false, onLoadMore: () => {}, empty: 'None',
          selection, onSelectionChange: setSelection, unselectable: ['B'], onRowAction: id => window.opened.push(id) });
      }
      createRoot(document.getElementById('root')).render(h(Harness));
    `,
  });
}, 60_000);

afterAll(async () => {
  await mounted?.close();
});

const picked = () => mounted.page.evaluate(() => (window as unknown as { picked: string[] }).picked);
const box = (id: string) => mounted.page.locator(`[data-row-id="${id}"]`).getByRole("checkbox");
// The box's input is visually hidden: a press lands on its label, as a person's does.
const press = (scope: ReturnType<typeof box>, force = false) => scope.locator("xpath=ancestor::label[1]").click({ force });

test("a row that cannot be picked shows a disabled box, ignores the press and the select-all, and still opens", async () => {
  await expect.poll(() => box("B").isDisabled()).toBe(true);
  // Pressed anyway (past Playwright's own check that it is disabled): nothing is picked; the press opens the row.
  await press(box("B"), true);
  await press(box("A"));
  await expect.poll(picked).toEqual(["A"]);
  await press(mounted.page.getByRole("columnheader").getByRole("checkbox"));
  await expect.poll(picked).toEqual(["A", "C"]);
  await mounted.page.locator('[data-row-id="B"] [role="rowheader"]').click();
  await expect.poll(() => mounted.page.evaluate(() => (window as unknown as { opened: string[] }).opened)).toEqual(["B", "B"]);
  expect(await picked()).toEqual(["A", "C"]);
});

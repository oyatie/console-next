// SPDX-License-Identifier: LicenseRef-Proprietary
import { AxeBuilder } from "@axe-core/playwright";
import { expect } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  mounted = await mountBrowserModule({
    slug: "sheet-grid-tip-test", lang: "en", readySelector: '[role="grid"]', viewport: { width: 640, height: 360 },
    moduleCode: `
      import { createElement as h } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { SheetGrid } from '/apps/web/src/ui/sheet-grid/sheet-grid.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('en');
      createRoot(document.getElementById('root')).render(h('main', null, h(SheetGrid, {
        rows: Array.from({ length: 40 }, (_, i) => ({ id: 'r' + i })), rowKey: (row) => row.id, leading: [], rowHeader: '#', label: 'People',
        columns: [{ key: 'unit', header: 'Unit', cell: (_, r) => ({ label: 'Unit ' + (r + 1), value: 'Nowhere', invalid: true, error: 'No such unit' }) }],
        tail: { header: 'Status', cell: () => ({ tone: 'error', content: '' }) }, parsePaste: () => [], onCell: () => {},
      })));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

test("what is said about a cell is a row of the sheet, in view and clear of the cell", async () => {
  const { page } = mounted, said = page.getByRole("grid").getByRole("status");
  await page.locator("#grid-2-0").click();
  await expect(said).toHaveText("No such unit");
  const { violations } = await new AxeBuilder({ page }).include('[role="grid"]').withRules(["aria-required-children", "aria-required-parent"]).analyze();
  expect(violations.map(({ id, nodes }) => `${id}: ${nodes.map((node) => node.target).join(" ")}`)).toEqual([]);
  await page.keyboard.press("PageDown");
  const cell = (await page.locator("[id^=grid-] input:focus").boundingBox())!, tip = (await said.boundingBox())!;
  expect(tip.y + tip.height).toBeLessThanOrEqual(360);
  expect(cell.y + cell.height).toBeLessThanOrEqual(tip.y);
});

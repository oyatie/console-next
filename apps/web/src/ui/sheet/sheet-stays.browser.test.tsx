// SPDX-License-Identifier: LicenseRef-Proprietary
// Choosing far down a long side sheet scrolls what is in it, never the sheet itself out of the window.
import { afterAll, beforeAll, expect as assert, test } from "vitest";
import { expect } from "@playwright/test";
import { openBrowserTestPage, startHarness } from "../../lib/browser-test";

let harness: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  harness = await startHarness("sheet-stays", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { loadCatalog } from '@console/i18n';
    import { Sheet } from '/apps/web/src/ui/sheet/sheet.tsx';
    import { ChoiceField } from '/apps/web/src/ui/choice/choice-field.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('en');
    const Day = ({ n }) => {
      const [value, set] = useState(null);
      return h(ChoiceField, { label: 'Day ' + n, required: false, value, onChange: set, options: [{ value: 'work', label: 'Work ' + n }, { value: 'rest', label: 'Rest ' + n }] });
    };
    createRoot(document.getElementById('root')).render(h(Sheet, { open: true, title: 'Rotation', onClose() {}, consequence: '', actions: null },
      Array.from({ length: 40 }, (_, i) => h(Day, { key: i, n: i + 1 }))));
  `);
}, 60_000);
afterAll(async () => { await harness?.close(); });

test.each([[1440, 900], [390, 844]])("a choice at the end of a long sheet leaves the sheet where it is (%i x %i)", async (width, height) => {
  const { page } = harness;
  await page.setViewportSize({ width, height });
  await openBrowserTestPage(page, harness.url, page.getByRole("dialog"));
  for (const n of [12, 25, 40]) {
    await page.getByText(`Work ${n}`, { exact: true }).click();
    await expect(page.getByRole("radio", { name: `Work ${n}`, exact: true })).toBeChecked();
    assert((await page.getByRole("dialog").boundingBox())!.y).toBe(0);
  }
  await expect(page.getByRole("heading", { name: "Rotation" })).toBeInViewport();
});

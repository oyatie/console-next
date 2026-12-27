// SPDX-License-Identifier: LicenseRef-Proprietary
// Choosing far down a dialog taller than the window scrolls what is in it, never the dialog itself.
import { afterAll, beforeAll, expect as assert, test } from "vitest";
import { expect } from "@playwright/test";
import { openBrowserTestPage, startHarness } from "../lib/browser-test";

let harness: Awaited<ReturnType<typeof startHarness>>;
beforeAll(async () => {
  harness = await startHarness("dialog-stays", `
    import { createElement as h, useState } from 'react';
    import { createRoot } from 'react-dom/client';
    import { loadCatalog } from '@console/i18n';
    import { Dialog } from '/apps/web/src/ui/dialog.tsx';
    import { ChoiceField } from '/apps/web/src/ui/choice/choice-field.tsx';
    import '/apps/web/src/app.css';
    await loadCatalog('en');
    const Line = ({ n }) => {
      const [value, set] = useState(null);
      return h(ChoiceField, { label: 'Line ' + n, required: false, value, onChange: set, options: [{ value: 'a', label: 'All ' + n }, { value: 'b', label: 'Some ' + n }] });
    };
    createRoot(document.getElementById('root')).render(h(Dialog, { open: true, title: 'Export', onClose() {} },
      Array.from({ length: 30 }, (_, i) => h(Line, { key: i, n: i + 1 }))));
  `);
}, 60_000);
afterAll(async () => { await harness?.close(); });

test.each([[1440, 900], [390, 500]])("a choice at the end of a tall dialog leaves the dialog where it is (%i x %i)", async (width, height) => {
  const { page } = harness;
  await page.setViewportSize({ width, height });
  await openBrowserTestPage(page, harness.url, page.getByRole("dialog"));
  const frame = page.locator(".dialog"), top = (await frame.boundingBox())!.y;
  for (const n of [15, 30]) {
    await page.getByText(`All ${n}`, { exact: true }).click();
    await expect(page.getByRole("radio", { name: `All ${n}`, exact: true })).toBeChecked();
    assert((await frame.boundingBox())!.y).toBe(top);
  }
});

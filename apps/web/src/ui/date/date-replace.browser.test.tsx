// SPDX-License-Identifier: LicenseRef-Proprietary
import { fmtDateInput, fmtDateShortWeekday } from "@console/i18n/format";
import { loadCatalog } from "@console/i18n";
import { expect as element } from "@playwright/test";
import { afterAll, beforeAll, test } from "vitest";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "date-replace-test",
    readySelector: "[aria-label=After]",
    moduleCode: `
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { DateInput } from '/apps/web/src/ui/date/date-input.tsx';
      import '/apps/web/src/app.css';
      await loadCatalog('ko');
      const Input = ({ label, displayFormat }) => {
        const [value, setValue] = useState('2026-11-20');
        return h(DateInput, { label, displayFormat, value, onChange: setValue, today: '2026-11-20' });
      };
      createRoot(document.getElementById('root')).render(h('main', null, h('input', { 'aria-label': 'Before' }), h(Input, { label: 'Start', displayFormat: 'short-weekday' }),
        h('input', { 'aria-label': 'Between' }), h(Input, { label: 'End', displayFormat: 'default' }), h('input', { 'aria-label': 'After' })));
    `,
  });
}, 60_000);
afterAll(async () => { await mounted?.close(); });

// The date written with its weekday changes as the field takes the focus; what the Tab marked must stay marked.
test.each([["Start", "Before", fmtDateShortWeekday], ["End", "Between", fmtDateInput]] as const)("a date typed after a Tab into %s replaces the old one, and a click keeps its place in it", async (label, before, written) => {
  const { page } = mounted;
  const input = page.getByRole("textbox", { name: label, exact: true });
  await element(input).toHaveValue(written("2026-11-20"));
  await page.getByRole("textbox", { name: before }).focus();
  await page.keyboard.press("Tab");
  await element(input).toBeFocused();
  await page.keyboard.type("2027-01-08");
  await page.getByRole("textbox", { name: before }).focus();
  await element(input).toHaveValue(written("2027-01-08"));
  await input.click();
  await element(input).toBeFocused();
  await element.poll(() => input.evaluate((el: HTMLInputElement) => el.selectionStart === el.selectionEnd)).toBe(true);
});

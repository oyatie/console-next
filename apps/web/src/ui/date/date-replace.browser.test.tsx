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

// The date written with its weekday changes to the text that is typed as the field takes the focus: a Tab and the first press mark it whole.
test.each([["Start", "Before", fmtDateShortWeekday], ["End", "Between", fmtDateInput]] as const)("a date typed after a Tab or a press into %s replaces the old one, and the next press sets the caret", async (label, before, written) => {
  const { page } = mounted;
  const input = page.getByRole("textbox", { name: label, exact: true }), out = page.getByRole("textbox", { name: before });
  const chosen = () => input.evaluate((el: HTMLInputElement) => el.selectionEnd! - el.selectionStart!);
  await element(input).toHaveValue(written("2026-11-20"));
  await out.focus();
  await page.keyboard.press("Tab");
  await element(input).toBeFocused();
  await page.keyboard.type("2027-01-08");
  await out.focus();
  await element(input).toHaveValue(written("2027-01-08"));
  await input.click();
  await element(input).toBeFocused();
  // A date that reads as it is typed keeps the browser's own caret.
  if (label === "Start") {
    await element.poll(chosen).toBe(fmtDateInput("2027-01-08").length);
    await page.keyboard.type("2027-02-09");
    await out.focus();
    await element(input).toHaveValue(written("2027-02-09"));
    await input.click();
    await input.click();
  }
  await element.poll(chosen).toBe(0);
});

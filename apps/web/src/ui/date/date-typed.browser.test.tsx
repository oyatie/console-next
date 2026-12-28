// SPDX-License-Identifier: LicenseRef-Proprietary
import { afterAll, beforeAll, beforeEach, test } from "vitest";
import { expect as dom } from "@playwright/test";
import { loadCatalog, t } from "@console/i18n";
import { fmtDate, fmtDateInput } from "@console/i18n/format";
import { mountBrowserModule, type MountedGallery } from "../../lib/gallery-browser-test";

let mounted: MountedGallery;
beforeAll(async () => {
  await loadCatalog("ko");
  mounted = await mountBrowserModule({
    slug: "date-typed-browser-test",
    readySelector: "main input",
    moduleCode: `
      import '/apps/web/src/app.css';
      import { createElement as h, useState } from 'react';
      import { createRoot } from 'react-dom/client';
      import { loadCatalog } from '@console/i18n';
      import { DateField } from '/apps/web/src/ui/date/date-field.tsx';
      import { EffectiveDateChip } from '/apps/web/src/reference/org/ui/effective-date-chip.tsx';
      await loadCatalog('ko');
      function App() {
        const [hired, setHired] = useState('');
        const [from, setFrom] = useState('2026-11-15');
        return h('main', { 'data-form-value': hired },
          h(DateField, { value: hired, onChange: setHired, label: 'Hire date', required: true, today: '2026-11-15', min: '2026-11-10' }),
          h(EffectiveDateChip, { setup: true, today: '2026-11-15', value: from, onChange: setFrom }));
      }
      createRoot(document.getElementById('root')).render(h(App));
    `,
  });
}, 60_000);
afterAll(() => mounted?.close());
beforeEach(() => mounted.page.reload());

test("the form has a complete date before the field is left", async () => {
  const { page } = mounted;
  const input = page.getByRole("textbox", { name: /^Hire date/ });
  const form = page.locator("main");
  await input.pressSequentially("2026111");
  await dom(form).toHaveAttribute("data-form-value", "");
  await input.pressSequentially("2");
  await dom(form).toHaveAttribute("data-form-value", "2026-11-12");
  await dom(input).toHaveValue("20261112");
  await input.press("Backspace");
  await input.pressSequentially("3");
  await dom(form).toHaveAttribute("data-form-value", "2026-11-13");
  await input.blur();
  await dom(input).toHaveValue(fmtDateInput("2026-11-13"));
});

test("Escape closes the effective date with the date typed in it", async () => {
  const { page } = mounted;
  const name = new RegExp(`^${t("orgUnit.gov.date")}`);
  const chip = page.getByRole("button", { name });
  await chip.click();
  const input = page.getByRole("textbox", { name });
  await input.fill("20250301");
  await input.press("Escape");
  await dom(input).toHaveCount(0);
  await dom(chip).toContainText(fmtDate("2025-03-01"));
});
